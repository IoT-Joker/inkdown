const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm'),{test}=require('node:test')
const root=process.env.INKDOWN_PROJECT||path.resolve(__dirname,'..'),ts=require(path.join(root,'node_modules/typescript'))
const source=ts.transpileModule(fs.readFileSync(path.join(root,'src/renderer/src/editor/deferredDiagrams.ts'),'utf8'),{compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022}}).outputText
const tick=()=>new Promise(r=>setImmediate(r))
function setup(fallback=false){
 const children=new Set(),rootNode={isConnected:true,parentElement:{},contains:n=>children.has(n)},idle=new Map();let serial=0,observer,mutate
 class IO{constructor(cb){this.cb=cb;this.nodes=new Set();observer=this}observe(n){if(this.nodes.has(n))return;this.nodes.add(n);queueMicrotask(()=>{if(this.nodes.has(n))this.cb([{target:n,isIntersecting:n.visible}])})}unobserve(n){this.nodes.delete(n)}disconnect(){this.nodes.clear()}show(n,value=true){n.visible=value;this.cb([{target:n,isIntersecting:value}])}}
 class MO{constructor(cb){mutate=cb}observe(){}disconnect(){}}
 const listeners=new Map(),timers=new Map();let clock=1000
 const exports={};vm.runInNewContext('(function(exports){'+source+'})',{IntersectionObserver:fallback?undefined:IO,MutationObserver:MO,performance:{now:()=>clock},window:{addEventListener:(name,fn)=>listeners.set(name,fn),removeEventListener:name=>listeners.delete(name),setTimeout:(fn,delay)=>{timers.set(++serial,{fn,at:clock+delay});return serial},clearTimeout:id=>timers.delete(id),requestIdleCallback:fn=>{idle.set(++serial,fn);return serial},cancelIdleCallback:id=>idle.delete(id)},Promise})(exports)
 const scheduler=new exports.DeferredDiagrams(rootNode)
 return {scheduler,rootNode,idle,scroll(){listeners.get('scroll')?.()},advance(ms){clock+=ms;for(const [id,t] of timers)if(t.at<=clock){timers.delete(id);t.fn()}},add(visible=false){const n={visible};children.add(n);return n},remove(n){children.delete(n);mutate()},show(n,value=true){observer.show(n,value)},async flush(){const entry=idle.entries().next().value;if(entry){idle.delete(entry[0]);entry[1]()}await tick()}}
}
test('offscreen charts do no rendering work',async()=>{const h=setup(),target=h.add();let calls=0;const p=h.scheduler.schedule(target,async()=>{calls++});await tick();await h.flush();assert.equal(calls,0);h.scheduler.dispose();await p})
test('visible rendering waits for an idle turn',async()=>{const h=setup(),target=h.add(true);let calls=0;const p=h.scheduler.schedule(target,async()=>{calls++});await tick();assert.equal(calls,0);await h.flush();await p;assert.equal(calls,1);h.scheduler.dispose()})
test('scroll starting after scheduling postpones the visible diagram',async()=>{
 const h=setup(),target=h.add(true);let calls=0
 const pending=h.scheduler.schedule(target,async()=>{calls++})
 await tick();h.scroll();await h.flush()
 assert.equal(calls,0)
 h.advance(170);await h.flush();await pending
 assert.equal(calls,1);h.scheduler.dispose()
})
test('visible charts render serially and yield between jobs',async()=>{const h=setup(),a=h.add(true),b=h.add(true),calls=[];let finish;const first=h.scheduler.schedule(a,()=>new Promise(r=>{calls.push('a');finish=r}));const second=h.scheduler.schedule(b,async()=>{calls.push('b')});await tick();await h.flush();assert.deepEqual(calls,['a']);await h.flush();assert.deepEqual(calls,['a']);finish();await first;await tick();assert.deepEqual(calls,['a']);await h.flush();await second;assert.deepEqual(calls,['a','b']);h.scheduler.dispose()})
test('replacing a queued visible chart runs only its latest source',async()=>{const h=setup(),target=h.add(true),calls=[];const first=h.scheduler.schedule(target,async()=>{calls.push('old')});await tick();const second=h.scheduler.schedule(target,async()=>{calls.push('new')});await first;await tick();await h.flush();assert.deepEqual(calls,['new']);await second;h.scheduler.dispose()})
test('removing a queued block cancels its render and releases its waiter',async()=>{const h=setup(),target=h.add();let calls=0;const p=h.scheduler.schedule(target,async()=>{calls++});h.remove(target);await p;await h.flush();assert.equal(calls,0);h.scheduler.dispose()})
test('cached disconnected editors do not render until reactivated',async()=>{const h=setup(),target=h.add(true);let calls=0;const p=h.scheduler.schedule(target,async()=>{calls++});await tick();h.rootNode.isConnected=false;await h.flush();assert.equal(calls,0);h.rootNode.isConnected=true;h.show(target);await h.flush();await p;assert.equal(calls,1);h.scheduler.dispose()})
test('disposing an editor cancels queued idle work',async()=>{const h=setup(),target=h.add(true);let calls=0;const p=h.scheduler.schedule(target,async()=>{calls++});await tick();h.scheduler.dispose();await p;await h.flush();await h.scheduler.schedule(target,async()=>{calls++});assert.equal(calls,0);assert.equal(h.idle.size,0)})
test('one failed chart does not starve later visible charts',async()=>{const h=setup(),a=h.add(true),b=h.add(true);let calls=0;const first=h.scheduler.schedule(a,async()=>{throw Error('invalid chart')});const rejected=assert.rejects(first,/invalid chart/);const second=h.scheduler.schedule(b,async()=>{calls++});await tick();await h.flush();await rejected;await h.flush();await second;assert.equal(calls,1);h.scheduler.dispose()})
test('platforms without IntersectionObserver retain immediate rendering',async()=>{const h=setup(true),target=h.add();let calls=0;await h.scheduler.schedule(target,async()=>{calls++});assert.equal(calls,1);h.scheduler.dispose()})

test('switching away before idle pauses work until the tab is visible again', async () => {
  const h = setup()
  const target = h.add(true)
  let renders = 0
  const job = h.scheduler.schedule(target, async () => { renders++ })
  await tick()
  h.scheduler.setActive(false)
  await h.flush()
  assert.equal(renders, 0)
  target.visible = false
  h.scheduler.setActive(true)
  await tick()
  await h.flush()
  assert.equal(renders, 0)
  h.show(target)
  await h.flush()
  await job
  assert.equal(renders, 1)
  h.scheduler.dispose()
})
