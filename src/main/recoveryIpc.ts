import { app, dialog, ipcMain, type IpcMainEvent, type IpcMainInvokeEvent } from 'electron'
import { join } from 'node:path'
import { translate } from '../shared/i18n'
import type { RecoveryChange } from '../shared/recoveryTypes'
import { getLocale } from './locale'
import { applyDrafts, listDrafts } from './recoveryFiles'
import { getMainWindow } from './window'

export function registerRecoveryIpc(): void {
  const directory = join(app.getPath('userData'), 'recovery')
  let tail: Promise<unknown> = Promise.resolve()
  function enqueue<T>(event: IpcMainEvent | IpcMainInvokeEvent, operation: () => Promise<T>): Promise<T> {
    const contents = getMainWindow(event.sender)?.webContents
    if (!contents || event.sender !== contents || event.senderFrame !== contents.mainFrame) {
      return Promise.reject(new Error('Recovery is restricted to the editor window'))
    }
    const pending = tail.then(operation)
    tail = pending.catch(() => {})
    return pending
  }

  ipcMain.handle('recovery:list', (event, legacy: string | null) =>
    enqueue(event, () => listDrafts(directory, legacy)))
  ipcMain.handle('recovery:write', (event, changes: RecoveryChange[]) =>
    enqueue(event, () => applyDrafts(directory, changes)))
  ipcMain.on('recovery:finish', (event, changes: RecoveryChange[]) => {
    void enqueue(event, () => applyDrafts(directory, changes))
      .catch(() => null)
      .then(failed => {
        try {
          const contents = getMainWindow(event.sender)?.webContents
          if ((!failed || failed.length) && contents && event.sender === contents && event.senderFrame === contents.mainFrame) {
            dialog.showErrorBox(translate(getLocale(), 'app.name'), translate(getLocale(), 'recovery.finishError'))
          }
        } finally { event.returnValue = failed }
      })
  })
}
