const fs=require('node:fs'),os=require('node:os'),path=require('node:path')
const root=process.env.INKDOWN_READING_ROOT||path.resolve(__dirname,'..')
if(!process.versions.electron){
  const {spawn}=require('node:child_process'),output=process.env.INKDOWN_READING_OUTPUT||fs.mkdtempSync(path.join(os.tmpdir(),'inkdown-reading-'))
  fs.mkdirSync(output,{recursive:true})
  const env={...process.env,INKDOWN_READING_ROOT:root,INKDOWN_READING_OUTPUT:output,INKDOWN_NO_SESSION_RESTORE:'1',INKDOWN_NO_SESSION_PERSIST:'1'}
  for(const key of Object.keys(env))if(/^INKDOWN_.*(?:CHECK|TEST|PROBE|SCREENSHOT|SHOT_)/.test(key))delete env[key]
  delete env.ELECTRON_RUN_AS_NODE
  const runner=path.join(output,'reading-runner.cjs');fs.copyFileSync(__filename,runner)
  const initial=path.join(output,'startup-reading.md')
  fs.writeFileSync(initial,'# Startup fixture\n\nRead only on first paint.\n')
  const child=spawn(path.join(root,'node_modules/electron/dist/electron.exe'),[runner,initial,'--user-data-dir='+path.join(output,'profile')],{cwd:root,env,stdio:'inherit'})
  const timer=setTimeout(()=>{child.kill();process.exitCode=1},90000)
  child.on('error',e=>{clearTimeout(timer);console.error(e);process.exitCode=1})
  child.on('exit',code=>{clearTimeout(timer);let passed=false;try{const r=JSON.parse(fs.readFileSync(path.join(output,'results.json'),'utf8'));passed=r.completed&&r.checks.length>=20&&r.checks.every(c=>c.pass)}catch{}console.log('Reading evidence: '+output);process.exitCode=code===0&&passed?0:1})
}else{
  const {app,BrowserWindow,session,clipboard}=require('electron'),wait=ms=>new Promise(r=>setTimeout(r,ms)),checks=[]
  const check=(name,pass,detail)=>{checks.push({name,pass:!!pass,detail});console.log(JSON.stringify(checks.at(-1)))}
  app.whenReady().then(()=>session.defaultSession.webRequest.onBeforeRequest({urls:['http://*/*','https://*/*']},(_d,cb)=>cb({cancel:true})))
  require(path.join(root,'out/main/index.js'))
  app.whenReady().then(async()=>{
    let win
    for(let i=0;i<120;i++){win=BrowserWindow.getAllWindows()[0];if(win&&await win.webContents.executeJavaScript('!!window.__inkdownMuya&&!!window.__inkdownApp?.tabs().length&&!!window.__inkdownCommands').catch(()=>false))break;await wait(100)}
    win.webContents.setBackgroundThrottling(false);win.setSize(1480,900);await wait(250)
    win.webContents.on('console-message',(_event,level,message)=>{if(level>=2)console.log('[reading renderer]',message)})
    const run=fn=>win.webContents.executeJavaScript('(async()=>{try{return await ('+fn.toString()+')()}catch(e){console.error(e.stack);throw e}})()')
    const typed=(key,modifiers=[])=>{win.webContents.sendInputEvent({type:'keyDown',keyCode:key,modifiers});win.webContents.sendInputEvent({type:'keyUp',keyCode:key,modifiers})}
    const initialAccess=await run(()=>({reading:window.__inkdownApp.readingMode(),path:window.__inkdownApp.activeTab()?.filePath,editable:window.__inkdownMuya.domNode.contentEditable}))
    check('cold launch opens file association directly in a locked reading tree',initialAccess.reading && /startup-reading\.md$/.test(initialAccess.path) && initialAccess.editable==='false',initialAccess)
    await run(()=>window.__inkdownMuya.domNode.focus())
    await win.webContents.insertText('UNWANTED COLD INPUT')
    check('cold-start typing does not enter the DOM or document',await run(()=>!window.__inkdownMuya.domNode.textContent.includes('UNWANTED')&&!window.__inkdownApp.activeTab().content.includes('UNWANTED')))
    await run(()=>window.__inkdownCommands.execute('file:new'))
    await run(()=>{window.__inkdownMuya.focus();window.__inkdownMuya.setCursorByOffset({anchor:{line:0,ch:0},focus:{line:0,ch:0}})})
    await win.webContents.insertText('Writable draft')
    await wait(200)
    check('new tab after reading accepts real text and records the edit',await run(()=>!window.__inkdownApp.readingMode()&&window.__inkdownApp.activeTab().content.includes('Writable draft')))
    const dialog=require('electron').dialog,oldOpen=dialog.showOpenDialog,oldAsk=dialog.showMessageBox
    const large=path.join(process.env.INKDOWN_READING_OUTPUT,'cancel-large.md')
    const chosen=path.join(process.env.INKDOWN_READING_OUTPUT,'dialog-reading.md')
    fs.writeFileSync(large,'');fs.truncateSync(large,20*1024*1024+1)
    fs.writeFileSync(chosen,'# Dialog document\n\nRead from Ctrl+O.\n')
    let confirmations=0
    try {
      dialog.showOpenDialog=async()=>({canceled:false,filePaths:[large,chosen]})
      dialog.showMessageBox=async()=>{confirmations++;return {response:1}}
      await run(()=>window.__inkdownCommands.execute('file:open'))
      const opened=await run(()=>({path:window.__inkdownApp.activeTab().filePath,reading:window.__inkdownApp.readingMode(),locked:!window.__inkdownMuya.domNode.isContentEditable,large:window.__inkdownApp.tabs().some(t=>t.filePath?.endsWith('cancel-large.md'))}))
      check('Open dialog skips the canceled large file and opens the next file in Reading',confirmations===1&&opened.path===chosen&&opened.reading&&opened.locked&&!opened.large,opened)
    } finally {dialog.showOpenDialog=oldOpen;dialog.showMessageBox=oldAsk}
    await run(()=>{window.__inkdownApp.settings().autoSave=false;window.__inkdownLoad('# Intro\r\n\r\nPlain **bold** text. [Second duplicate](#repeat-1). Note[^n].\r\n\r\n- [ ] Protected task\r\n\r\n'+Array.from({length:55},(_,i)=>'Paragraph '+i+' with enough reading text to occupy pages.').join('\r\n\r\n')+'\r\n\r\n## Repeat\r\n\r\n'+Array.from({length:35},(_,i)=>'Middle '+i+' reading text.').join('\r\n\r\n')+'\r\n\r\n## Repeat\r\n\r\nEnd.\r\n\r\n[^n]: Footnote text.\r\n');window.__readingOriginal=window.__inkdownApp.activeTab().content})
    await wait(300)
    // 阅读态现在是独立开关（默认关闭 = 可编辑），本测试全部假定只读，
    // 因此显式进入阅读模式。
    await run(async()=>{ if(!window.__inkdownApp.readingMode?.()) await window.__inkdownCommands.execute('view:toggleReading') })
    await wait(400)
    const locked=await run(()=>{const root=window.__inkdownMuya.domNode;return {root:root.contentEditable,editable:root.querySelectorAll('[contenteditable="true"]').length}})
    check('reading root and descendants are not editable',locked.root==='false'&&locked.editable===0,locked)
    check('CRLF renders headings while keeping the original stored bytes',await run(()=>{window.__readingRendered=window.__inkdownMuya.getMarkdown();return window.__inkdownMuya.getTOC().length===3&&window.__inkdownApp.activeTab().content===window.__readingOriginal&&window.__readingOriginal.includes('\r\n')}))
    if(locked.root!=='false')throw Error('Reading build is not loaded: editable WYSIWYG still active')
    await run(()=>{window.__inkdownMuya.domNode.focus({preventScroll:true})})
    typed('a',['control']);await wait(50)
    const selected=await run(()=>getSelection().toString())
    check('native select-all selects visible prose without Markdown syntax',selected.includes('Plain bold text.')&&!selected.includes('**bold**')&&!selected.startsWith('# Intro'),selected.slice(0,160))
    const previousClipboard=clipboard.readText();clipboard.writeText('reading sentinel');typed('c',['control']);await wait(100)
    check('Ctrl+C copies the native browser text selection',clipboard.readText()===selected,clipboard.readText().slice(0,160));clipboard.writeText(previousClipboard)
    await run(()=>{const bold=window.__inkdownMuya.domNode.querySelector('strong'),range=document.createRange();range.selectNode(bold);getSelection().removeAllRanges();getSelection().addRange(range)})
    await run(()=>window.__inkdownCommands.execute('edit:copyMarkdown'))
    check('Copy Markdown uses only the selected rendered text',clipboard.readText()==='bold',clipboard.readText().slice(0,120))
    await run(()=>window.__inkdownCommands.execute('edit:copyHtml'))
    check('Copy HTML clones only the selected sanitized rich fragment',/<strong\b/.test(clipboard.readText())&&clipboard.readText().includes('bold')&&!clipboard.readText().includes('Paragraph 0')&&!clipboard.readText().includes('contenteditable'),clipboard.readText().slice(0,160))
    clipboard.writeText(previousClipboard)
    typed('b',['control']);typed('Delete');await win.webContents.insertText('UNWANTED INPUT');await wait(100)
    check('format shortcut, Delete and text input preserve original Markdown bytes',await run(()=>window.__inkdownApp.activeTab().content===window.__readingOriginal&&window.__inkdownMuya.getMarkdown()===window.__readingRendered))
    const canceled=await run(()=>{const root=window.__inkdownMuya.domNode;return ['beforeinput','paste','cut','drop'].map(type=>{const e=new Event(type,{bubbles:true,cancelable:true});root.dispatchEvent(e);return e.defaultPrevented})})
    check('beforeinput paste cut and drop are canceled',canceled.every(Boolean),canceled)
    check('checkbox clicks cannot toggle or change Markdown',await run(()=>{const box=window.__inkdownMuya.domNode.querySelector('input[type="checkbox"]');const before=box.checked;box.click();return box.disabled&&box.checked===before&&window.__inkdownApp.activeTab().content===window.__readingOriginal}))
    await run(async()=>{for(const id of ['format:strong','paragraph:table','edit:pastePlain','edit:duplicate','edit:undo','edit:replace'])await window.__inkdownCommands.execute(id)})
    check('menu and IPC command mutation paths are blocked',await run(()=>window.__inkdownApp.activeTab().content===window.__readingOriginal))
    await run(()=>{window.dispatchEvent(new CustomEvent('inkdown:find',{detail:{action:'replaceAll',keyword:'Plain',replacement:'CHANGED'}}))})
    check('replace event cannot bypass reading protection',await run(()=>window.__inkdownApp.activeTab().content===window.__readingOriginal))
    await run(async()=>{await window.__inkdownCommands.execute('view:toggleOutline');getSelection().removeAllRanges();document.querySelector('.editor-scroll').scrollTop=0})
    await wait(100)
    await run(()=>{document.querySelector('.heading-filter').focus();return window.__inkdownCommands.execute('app:commandPalette')});await wait(60)
    check('command palette focuses the search input on open',await run(()=>document.activeElement===document.querySelector('.palette-input')))
    typed('Escape');await wait(50)
    check('dismissing the palette restores keyboard focus',await run(()=>!document.querySelector('.palette')&&document.activeElement===document.querySelector('.heading-filter')))
    const first=await run(()=>document.querySelector('.editor-scroll').scrollTop)

    await run(()=>document.querySelector('.outline-toggle:not(.placeholder)').click())
    const fillHeadingSearch = async (value) => {
      await win.webContents.executeJavaScript('(' + ((text) => {
        const input = document.querySelector('.heading-filter')
        input.focus()
        input.value = text
        input.dispatchEvent(new Event('input', {bubbles:true}))
      }).toString() + ')(' + JSON.stringify(value) + ')')
      await wait(40)
    }
    await fillHeadingSearch('Missing')
    check('outline search reports no matches', await run(()=>!!document.querySelector('#outline-results [role="status"]') && !document.querySelector('.search-hit')))
    await fillHeadingSearch('Intro rEpEaT')
    check('outline search finds both folded headings under their parent', await run(()=>document.querySelectorAll('.search-hit').length===2 && document.querySelector('.search-hit small').textContent==='Intro'))
    typed('Down');typed('Return');await wait(120)
    check('keyboard jumps to the chosen duplicate in filtered results', await run(()=>document.querySelectorAll('.search-hit')[1].classList.contains('active') && !document.querySelector('.reading-back').disabled))
    typed('Escape');await wait(80)
    check('clearing outline search preserves the original fold state', await run(()=>document.querySelector('.heading-filter').value==='' && document.querySelectorAll('.outline-row').length===1))
    await run(()=>{document.querySelector('.reading-back').click();document.querySelector('.outline-toggle:not(.placeholder)').click()});await wait(100)
    check('returning from a filtered jump restores the same reading position', await run(()=>document.querySelector('.editor-scroll').scrollTop)===first)
    await run(()=>document.querySelectorAll('.outline-row')[2].click());await wait(120)
    check('outline jump highlights the second duplicate and enables Back',await run(()=>document.querySelectorAll('.outline-row')[2].classList.contains('active')&&!document.querySelector('.reading-back').disabled))
    typed('Left',['alt']);await wait(100)
    check('Alt+Left restores the prior reading position',await run(()=>document.querySelector('.editor-scroll').scrollTop)===first)
    await run(()=>{[...window.__inkdownMuya.domNode.querySelectorAll('.mu-link,a')].find(e=>(e.getAttribute('href')||e.href)==='#repeat-1').click()});await wait(100)
    check('plain duplicate-heading link reaches its independent destination',await run(()=>document.querySelectorAll('.outline-row')[2].classList.contains('active')))
    await run(()=>document.querySelector('.reading-back').click());await wait(100)
    check('visible Back restores the position before an internal link',await run(()=>document.querySelector('.editor-scroll').scrollTop)===first)
    await run(()=>window.__inkdownMuya.domNode.querySelector('sup.mu-inline-footnote-identifier a').click());await wait(100)
    check('footnote reference reaches its actual note and creates history',await run(()=>{const n=window.__inkdownMuya.domNode.querySelector('.mu-footnote'),s=document.querySelector('.editor-scroll');return n.getBoundingClientRect().top<s.getBoundingClientRect().bottom&&!document.querySelector('.reading-back').disabled}))
    await run(()=>window.__inkdownMuya.domNode.querySelector('.mu-footnote-backlink').click());await wait(100)
    check('footnote backlink reaches the reference without editing',await run(()=>{const n=window.__inkdownMuya.domNode.querySelector('sup.mu-inline-footnote-identifier'),s=document.querySelector('.editor-scroll');return n.getBoundingClientRect().top>=s.getBoundingClientRect().top&&n.getBoundingClientRect().top<s.getBoundingClientRect().bottom&&window.__inkdownApp.activeTab().content===window.__readingOriginal}))
    await run(async()=>{await window.__inkdownCommands.execute('view:toggleColumns')});await wait(160)
    await run(()=>document.querySelectorAll('.outline-row')[2].click());await wait(140)
    check('dual-page outline navigation reaches a complete adjacent pair',await run(()=>{const s=document.querySelector('.editor-scroll'),step=(window.__inkdownMuya.domNode.clientWidth+64)/2;return s.classList.contains('is-columns')&&s.scrollLeft>0&&Math.abs(s.scrollLeft/step-Math.round(s.scrollLeft/step))<.01&&document.querySelectorAll('.outline-row')[2].classList.contains('active')}))
    await run(()=>document.querySelector('.reading-back').click());await wait(140)
    check('dual-page Back keeps navigation inside the original document',await run(()=>window.__inkdownApp.activeTab().content===window.__readingOriginal))
    const oldId=await run(()=>window.__inkdownApp.activeTab().id)
    await run(async()=>{await window.__inkdownCommands.execute('file:new');window.__inkdownLoad('# Other tab\n\nIndependent history.')});await wait(120)
    check('new tab has no leaked Back history',await run(()=>document.querySelector('.reading-back').disabled))
    await win.webContents.executeJavaScript('window.__inkdownApp.setActive('+JSON.stringify(oldId)+')');await wait(160)
    check('cached tab remains read-only and retains original bytes',await run(()=>window.__inkdownMuya.domNode.contentEditable==='false'&&window.__inkdownApp.activeTab().content===window.__readingOriginal))
    await run(()=>document.querySelector('.view-switch button:last-child').click());await wait(100)
    await run(()=>{const ta=document.querySelector('.source-editor');ta.focus();ta.setSelectionRange(ta.value.length,ta.value.length)});await win.webContents.insertText('\n\nSource edit accepted.');await wait(100)
    check('Source remains editable',await run(()=>window.__inkdownApp.activeTab().content.includes('Source edit accepted.')))
    await run(()=>document.querySelectorAll('.view-switch button')[1].click());await wait(100)
    check('Split remains an editable source view',await run(()=>window.__inkdownApp.viewMode()==='split'&&!document.querySelector('.source-editor').readOnly))
    await run(()=>document.querySelector('.view-switch button:first-child').click());await wait(140)
    // 回到所见即所得默认是可编辑；再点一次状态栏按钮才进入阅读态。
    await run(async()=>{ if(!window.__inkdownApp.readingMode()) { document.querySelector('.view-switch button:first-child').click() } });await wait(160)
    check('returning to Reading locks a rebuilt tree',await run(()=>window.__inkdownMuya.domNode.contentEditable==='false'&&!window.__inkdownMuya.domNode.querySelector('[contenteditable="true"]')))
    await run(()=>{window.__inkdownLoad('# A\n\n[B](#b)\n\n> # Nested\n\n'+Array.from({length:45},(_,i)=>'Nested fixture paragraph '+i).join('\n\n')+'\n\n# B\n\nTarget B.');document.querySelector('.view-switch button:first-child').click()});await wait(140)
    // 载入新文档后回到所见即所得默认可编辑；显式进入阅读态再测跳转
    await run(async()=>{ if(!window.__inkdownApp.readingMode()) await window.__inkdownCommands.execute('view:toggleReading') });await wait(220)
    await run(()=>{[...window.__inkdownMuya.domNode.querySelectorAll('.mu-link,a')].find(e=>(e.getAttribute('href')||e.href)==='#b').click()});await wait(180)
    check('nested blockquote headings do not shift top-level TOC link indices',await run(()=>{const rows=[...document.querySelectorAll('.outline-row')];return rows.length===2&&rows[1].textContent.trim()==='B'&&rows[1].classList.contains('active')}))
    const origin=path.join(process.env.INKDOWN_READING_OUTPUT,'origin.md'),destination=path.join(process.env.INKDOWN_READING_OUTPUT,'linked.markdown')
    fs.writeFileSync(origin,'# Origin\n\n[Other document](linked.markdown#destination)\n')
    fs.writeFileSync(destination,'# Target\n\n'+Array.from({length:35},(_,i)=>'Linked content '+i).join('\n\n')+'\n\n## Destination\n\nReached.\n')
    await win.webContents.executeJavaScript('window.__inkdownApp.openPath('+JSON.stringify(origin)+')');await wait(120)
    // 阅读态是独立开关，切文档后需确保仍处于只读，跳转逻辑才走阅读路径
    await run(async()=>{ if(!window.__inkdownApp.readingMode()) await window.__inkdownCommands.execute('view:toggleReading') });await wait(200)
    await run(()=>{[...window.__inkdownMuya.domNode.querySelectorAll('.mu-link,a')].find(e=>(e.getAttribute('href')||e.href)?.includes('linked.markdown')).click()})
    for(let i=0;i<40;i++){if(await run(()=>/linked\.markdown$/.test(window.__inkdownApp.activeTab().filePath||'')))break;await wait(50)}await wait(150)
    check('relative Markdown links open inside the app and reach their fragment',await run(()=>/linked\.markdown$/.test(window.__inkdownApp.activeTab().filePath||'')&&[...document.querySelectorAll('.outline-row.active')].some(e=>e.textContent.trim()==='Destination')))
    // 切到新文档后仍在阅读态；若不在则显式进入（阅读态不随标签切换自动开启）
    await run(async()=>{ if(!window.__inkdownApp.readingMode()) await window.__inkdownCommands.execute('view:toggleReading') });await wait(200)
    const rich=fs.readFileSync(path.join(root,'examples/comprehensive-test.md'),'utf8')
    await win.webContents.executeJavaScript('window.__inkdownLoad('+JSON.stringify(rich)+')');await wait(150)
    // 载入富文档后显式回到阅读态（默认是可编辑）
    await run(async()=>{ if(!window.__inkdownApp.readingMode()) await window.__inkdownCommands.execute('view:toggleReading') });await wait(250)
    const charts=await run(()=>window.__inkdownMuya.domNode.querySelectorAll('.mu-diagram-preview').length)
    for(let i=0;i<charts;i++){await win.webContents.executeJavaScript('window.__inkdownMuya.domNode.querySelectorAll(\'.mu-diagram-preview\')['+i+'].scrollIntoView({block:\'center\',inline:\'nearest\'})');await wait(250)}
    // 图表按需渲染：滚动到位后再等 SVG 出现（滚动静止后才绘制）
    for(let i=0;i<40;i++){const n=await run(()=>window.__inkdownMuya.domNode.querySelectorAll('.mu-diagram-preview svg').length);if(n>=3)break;await wait(150)}
    check('reading keeps full local charts and the rich document unchanged',(await run(()=>window.__inkdownMuya.domNode.querySelectorAll('.mu-diagram-preview svg').length>=3&&window.__inkdownMuya.domNode.contentEditable==='false'))&&await run(()=>window.__inkdownApp.activeTab().content)===rich)
    fs.writeFileSync(path.join(process.env.INKDOWN_READING_OUTPUT,'reading.png'),(await win.webContents.capturePage()).toPNG())
    const priorCopyText = clipboard.readText()
    try {
      await require(path.join(root, 'scripts/reading-code-copy-check.js'))({ win, run, check, readClipboard: () => clipboard.readText() })
    } finally { clipboard.writeText(priorCopyText) }
    fs.writeFileSync(path.join(process.env.INKDOWN_READING_OUTPUT,'results.json'),JSON.stringify({completed:true,checks},null,2))
    app.exit(checks.every(c=>c.pass)?0:1)
  }).catch(e=>{check('runtime exception',false,String(e.stack));fs.writeFileSync(path.join(process.env.INKDOWN_READING_OUTPUT,'results.json'),JSON.stringify({completed:false,checks},null,2));app.exit(1)})
}
