/**
 * 发布前校验：确认打包产物真的包含本版本的新代码。
 * 判据是特征符号，不是时间戳（打包后补提交会让时间戳不可靠）。
 */
const fs = require('fs')
const path = require('path')

const root = path.join(__dirname, '..')
const asar = path.join(root, 'release', 'win-unpacked', 'resources', 'app.asar')
const pkgVersion = require(path.join(root, 'package.json')).version

if (!fs.existsSync(asar)) {
  console.error('未找到 app.asar')
  process.exit(1)
}

const buf = fs.readFileSync(asar)

/**
 * 本版本必须存在的特征符号。
 * 只挑「运行期会保留」的名字：函数名、类名、状态字段。
 * 注意不要用 import 路径（打包时会被内联，字符串消失）或纯类型名（编译后不存在）。
 */
const FEATURES = [
  // 1.6.0 新增
  ['selectionWordCount', '选字统计'],
  ['parkSession', '标签独立窗口：会话停放'],
  ['resumeRendering', '标签独立窗口：渲染恢复'],
  ['orbEnabled', '工具圆盘开关'],
  ['editor-session', '独立会话层'],
  ['markdownShellNew', 'Windows 右键新建 Markdown'],
  // 1.5.0（保留，确认没有回退）
  ['FileDiffDialog', '文件差异对比对话框'],
  ['tableClipboard', '表格复制'],
  ['localLink', '本地链接处理'],
  ['closedTabs', '已关闭标签'],
  // 1.4.0（保留，确认没有回退）
  ['restoreRecovery', '恢复记录重构：新的恢复入口'],
  ['finishRecovery', '恢复记录重构：退出同步屏障'],
  ['deferredSessionFiles', '文件关联启动时的会话延迟'],
  ['ReadingPlaces', '阅读位置跟踪'],
  ['outlineActiveIndex', '大纲跟随当前位置'],
  ['closeEditorMenu', '右键菜单监听清理']
]

let bad = 0
for (const [key, desc] of FEATURES) {
  const ok = buf.includes(key)
  if (!ok) bad++
  console.log(`${ok ? 'OK  ' : 'MISS'}  ${key.padEnd(24)} ${desc}`)
}

/** 读取 asar 内某个文件的原始内容。 */
function readAsarFile(name) {
  const fd = fs.openSync(asar, 'r')
  try {
    const b = Buffer.alloc(16)
    fs.readSync(fd, b, 0, 16, 0)
    const headerSize = b.readUInt32LE(12)
    const h = Buffer.alloc(headerSize)
    fs.readSync(fd, h, 0, headerSize, 16)
    const root = JSON.parse(h.toString('utf8').replace(/\0+$/g, ''))
    const node = root.files[name]
    if (!node) return null
    // asar 头里的 offset 可能被序列化成字符串（大整数），必须转数值
    const offset = Number(node.offset)
    const size = Number(node.size)
    const out = Buffer.alloc(size)
    fs.readSync(fd, out, 0, size, 16 + headerSize + offset)
    return out
  } finally {
    fs.closeSync(fd)
  }
}

// 版本号必须与 package.json 一致（asar 里那份是打包时写入的）
const pkgRaw = readAsarFile('package.json')
let versionOk = false
if (pkgRaw) {
  // 不直接 JSON.parse：electron-builder 写出的文件带 BOM，
  // 且不同环境对 BOM 的处理不一致。直接用正则取版本字段最稳。
  const text = pkgRaw.toString('utf8')
  const m = text.match(/"version"\s*:\s*"([^"]+)"/)
  versionOk = !!m && m[1] === pkgVersion
  if (!versionOk) console.log('      (读到版本: ' + (m ? m[1] : '未找到') + ')')
}
if (!versionOk) bad++
console.log(`${versionOk ? 'OK  ' : 'MISS'}  ${'版本 ' + pkgVersion} 与 package.json 一致`)

const exe = path.join(root, 'release', `Inkdown-Setup-${pkgVersion}.exe`)
if (!fs.existsSync(exe)) {
  console.error(`未找到安装包 Inkdown-Setup-${pkgVersion}.exe`)
  bad++
} else {
  console.log(`OK    安装包存在 ${(fs.statSync(exe).size / 1024 / 1024).toFixed(1)} MB`)
}

process.exit(bad === 0 ? 0 : 1)
