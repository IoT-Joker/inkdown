import { dialog, ipcMain, type BrowserWindow, type IpcMainInvokeEvent, type WebContents } from 'electron'
import { randomUUID } from 'node:crypto'
import { open, rename, rm } from 'node:fs/promises'
import { basename, dirname, join } from 'node:path'
import { normalizeExportOptions, type ExportPreviewPage, type ExportPreviewResult } from '../shared/exportOptions'
import { previewHtmlPdf, previewPdfPage, releasePdfPreview } from './exportWindow'

interface Layout extends ExportPreviewResult {
  id: string
  pages: Map<number, ExportPreviewPage>
  imageBytes: number
}

interface PreviewSession {
  id: string
  html: string
  layouts: Map<string, Layout>
  active?: Layout
  selection: number
  unwatch: () => void
}

function trimLayouts(doc: PreviewSession): void {
  let size = 0
  for (const layout of doc.layouts.values()) size += layout.pdf.byteLength + layout.imageBytes
  while (doc.layouts.size > 1 && (doc.layouts.size > 3 || size > 24 * 1024 * 1024)) {
    const [key, oldest] = doc.layouts.entries().next().value!
    doc.layouts.delete(key)
    size -= oldest.pdf.byteLength + oldest.imageBytes
  }
}

/** Only a main-process print result can become a selectable, savable layout. */
export function registerExportPreviewIpc(getWindow: (sender: WebContents) => BrowserWindow | null): void {
  const sessions = new Map<WebContents, PreviewSession>()
  let rasterizing: Promise<void> | undefined
  let printing: Promise<void> = Promise.resolve()

  function editor(event: IpcMainInvokeEvent): WebContents {
    const sender = event.sender
    if (sender !== getWindow(sender)?.webContents || sender.isDestroyed() || event.senderFrame !== sender.mainFrame) {
      throw new Error('PDF preview requires the active editor window')
    }
    return sender
  }

  function close(sender: WebContents): Promise<void> {
    const session = sessions.get(sender)
    if (session) {
      session.unwatch()
      session.layouts.clear()
      session.active = undefined
    }
    sessions.delete(sender)
    return sessions.size ? Promise.resolve() : releasePdfPreview()
  }

  function document(sender: WebContents, id: string): PreviewSession {
    const session = sessions.get(sender)
    if (!session || session.id !== id) throw new Error('PDF preview released or cancelled')
    return session
  }

  function layoutFor(doc: PreviewSession, layoutId: string): Layout {
    const layout = doc.active
    if (!layout || layout.id !== layoutId) throw new Error('PDF preview layout changed')
    return layout
  }

  ipcMain.handle('app:beginExportPreview', (event, html: string) => {
    const sender = editor(event)
    void close(sender)
    const dispose = () => { void close(sender) }
    const navigate = (details: Electron.Event<Electron.WebContentsDidStartNavigationEventParams>) => {
      if (details.isMainFrame && !details.isSameDocument) dispose()
    }
    sender.once('destroyed', dispose)
    sender.once('render-process-gone', dispose)
    sender.on('did-start-navigation', navigate)
    const session: PreviewSession = {
      id: randomUUID(), html, layouts: new Map(), selection: 0,
      unwatch() {
        sender.removeListener('destroyed', dispose)
        sender.removeListener('render-process-gone', dispose)
        sender.removeListener('did-start-navigation', navigate)
      }
    }
    sessions.set(sender, session)
    return session.id
  })

  ipcMain.handle('app:previewExport', async (event, id: string, input: unknown) => {
    const sender = editor(event)
    const doc = document(sender, id)
    const selection = ++doc.selection
    const check = () => {
      if (sessions.get(sender) !== doc || doc.selection !== selection) throw new Error('PDF preview released or cancelled')
    }
    const options = normalizeExportOptions(input)
    const key = JSON.stringify(options)
    let layout = doc.layouts.get(key)
    if (doc.active !== layout) {
      doc.active = undefined
      if (sessions.size === 1) void releasePdfPreview()
    }
    if (!layout) {
      const job = printing.then(async () => {
        check()
        const result = await previewHtmlPdf(doc.html, options)
        check()
        return { ...result, id: randomUUID(), pages: new Map<number, ExportPreviewPage>(), imageBytes: 0 }
      })
      printing = job.then(() => {}, () => {})
      layout = await job
      check()
    }
    doc.layouts.delete(key)
    doc.layouts.set(key, layout)
    doc.active = layout
    trimLayouts(doc)
    return { layoutId: layout.id, byteLength: layout.pdf.byteLength, issues: layout.issues }
  })

  ipcMain.handle('app:previewExportPage', async (event, id: string, layoutId: string, page: number) => {
    const sender = editor(event)
    const doc = document(sender, id)
    const selection = doc.selection
    const layout = layoutFor(doc, layoutId)
    const cached = layout.pages.get(page)
    if (cached) {
      layout.pages.delete(page)
      layout.pages.set(page, cached)
      return cached
    }
    // The rasterizer has one live PDF. Serialize requests from different
    // editors so one document cannot dispose another's page mid-capture.
    const check = () => {
      if (sessions.get(sender) !== doc || selection !== doc.selection) throw new Error('PDF preview layout changed')
    }
    const render = () => {
      check()
      return previewPdfPage(layout.pdf, page)
    }
    const job = rasterizing ? rasterizing.then(render) : render()
    const clear = () => { if (rasterizing === pending) rasterizing = undefined }
    const pending = job.then(clear, clear)
    rasterizing = pending
    const result = await job
    check()
    const bytes = result.image.length * 2
    if (bytes <= 8 * 1024 * 1024 && !layout.pages.has(result.page)) {
      layout.pages.set(result.page, result)
      layout.imageBytes += bytes
      while (layout.pages.size > 10 || layout.imageBytes > 8 * 1024 * 1024) {
        const [oldPage, old] = layout.pages.entries().next().value!
        layout.pages.delete(oldPage)
        layout.imageBytes -= old.image.length * 2
      }
      trimLayouts(doc)
    }
    return result
  })

  ipcMain.handle('app:saveExportPreview', async (event, id: string, layoutId: string, defaultName: string) => {
    const sender = editor(event)
    const doc = document(sender, id)
    const selection = doc.selection
    layoutFor(doc, layoutId)
    const result = await dialog.showSaveDialog(getWindow(event.sender)!, {
      defaultPath: basename(defaultName), filters: [{ name: 'PDF', extensions: ['pdf'] }]
    })
    if (result.canceled || !result.filePath) return false
    const currentPdf = () => {
      editor(event)
      if (document(sender, id).selection !== selection) throw new Error('PDF preview layout changed')
      return layoutFor(doc, layoutId).pdf
    }
    const pdf = currentPdf()
    const target = result.filePath
    const temporary = join(dirname(target), '.inkdown-' + randomUUID() + '.tmp')
    const file = await open(temporary, 'wx')
    try {
      try { await file.writeFile(pdf) } finally { await file.close() }
      currentPdf()
      await rename(temporary, target)
      return true
    } finally { await rm(temporary, { force: true }) }
  })

  ipcMain.handle('app:releaseExportPreview', (event, id: string) => {
    const sender = editor(event)
    if (sessions.get(sender)?.id === id) return close(sender)
  })
}
