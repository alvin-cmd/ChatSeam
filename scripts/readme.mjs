// Render the shipped panel in a network-free MCP Apps test host.
// All screenshots use synthetic data. This never launches the helper or reads a Codex profile.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {chromium} from "playwright-core";

const root = fileURLToPath(new URL("../", import.meta.url));
const panel = await fs.readFile(path.join(root, "plugin/ui/dashboard.html"), "utf8");
const out = path.join(root, "docs/images");
const at = Date.parse("2026-10-12T18:42:00Z")/1000;
const chats = [
  ["Handle a held replay key", "ClipSync", "Pinned"],
  ["Review the display layout", "DisplayLab", "Pinned"],
  ["Trim the replay buffer", "ClipSync", "Recording"],
  ["Test monitor disconnects", "DisplayLab", "Testing"],
  ["Document the portable build", "ClipSync", "Release"],
  ["Restore window positions", "DisplayLab", "Testing"]
].map(([title,project,section], n) => ({
  id:"t:"+n, title, project, section, pinned:section==="Pinned", updatedAt:at-n*2800
}));

function fixture(mode) {
  const laptop=mode==="laptop" || mode==="prepared";
  return {
    device:{id:"local",name:laptop?"Travel laptop":"Studio desktop"},
    status:{enabled:mode!=="setup",paused:false,state:"connected",lastSync:at},
    devices:[{id:"peer", name:laptop?"Studio desktop":"Travel laptop",
      kind:laptop?"desktop":"laptop",state:"online",lastSync:at}],
    settings:{conversations:true,projects:true,attachments:true,files:false,excludes:[]},
    projects:["ClipSync","DisplayLab"].map((name,n)=>({
      id:"p:"+n, name, path:"D:\\Projects\\"+name, files:false
    })),
    conversations:mode.startsWith("cover-")?chats.slice(0,3):chats,
    handoffs:mode==="prepared"?[{...chats[0],threadId:"destination"}]:[],
    conflicts:mode==="conflict"?[{...chats[0],kind:"Conversation"}]:[]
  };
}
function reply(mode, {action, id}) {
  const state=fixture(mode);
  switch (action) {
    case "status": case "browse": return state;
    case "open": return {...state,conversation:{
      ...chats.find(c=>c.id===id),messages:[
        {role:"user",text:"Why does holding F9 save two replays?"},
        {role:"assistant",text:"Windows repeats the key press while F9 is held down. Ignore repeated events until the key is released, then accept the next press."}
      ]
    }};
    case "pair": return {...state,pairing:{code:"58310429",name:"Travel laptop"}};
    case "handoff_check": return {...state,handoff:{
      status:"ready",ready:true,online:true,name:"Travel laptop",project:"0",dirty:true,
      path:"C:\\Work\\ClipSync",files:false,message:"Review the laptop’s working folder before continuing."
    }};
    case "versions": return {...state,
      versions:[0,1,2].map(n=>({id:["784b279d","ce37f0a2","3a110b0c"][n].padEnd(64,"0"),createdAt:at-n*3600,size:4108-n*370})),
      comparison:{revision:"one",alternatives:1,note:"First difference at message 3",
        local:{time:at,size:4108,excerpt:"Ignore repeat events while the key is down."},
        remote:{time:at-176,size:4160,excerpt:"Trigger the replay on key release."}}
    };
    default: throw Error("Unexpected action during capture: "+action);
  }
}
const browser=await chromium.launch({
  executablePath:process.env.CHATSEAM_BROWSER||"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
  headless:true,args:["--disable-lcd-text","--font-render-hinting=none"]
});
try {
  const page=await browser.newPage({viewport:{width:720,height:800},deviceScaleFactor:2,
    locale:"en-GB",timezoneId:"UTC",colorScheme:"dark",reducedMotion:"reduce"});
  page.setDefaultTimeout(5500);
  const errors=[];
  page.on("pageerror",error=>errors.push(error.message));
  const bridge='<script>addEventListener("message",async e=>{const m=e.data;if(m?.id==null)return;'+
    'const host=[...document.querySelectorAll("iframe")].find(f=>f.contentWindow===e.source);if(!host)return;'+
    'const result=m.method==="ui/initialize"?{protocolVersion:"2026-01-26",hostContext:{theme:"dark"}}:'+
    '{structuredContent:await window.callPlugin(host.name,m.params.arguments)};'+
    'e.source.postMessage({jsonrpc:"2.0",id:m.id,result},e.origin)});</script>';
  await page.exposeFunction("callPlugin",reply);
  await page.route("**/*",route=>{
    const url=new URL(route.request().url());
    if(url.hostname!=="chatseam.invalid")return route.abort();
    const mode=url.searchParams.get("mode")||"desktop";
    const host='<!DOCTYPE html><style>body,iframe{margin:0;border:0;width:100vw;height:100vh;display:block;background:#212121}</style>'+
        '<iframe name="'+mode+'" src="/panel"></iframe>'+bridge;
    return route.fulfill({contentType:"text/html; charset=utf-8",body:url.pathname==="/panel"?panel:host});
  });
  const app=page.frameLocator("iframe");
  const button=(name)=>app.getByRole("button",{name,exact:true}).first();
  const tab=(name)=>app.getByRole("tab",{name,exact:true}).click();
  async function load(mode="desktop", width=680) {
    await page.setViewportSize({width,height:820});
    await page.goto("https://chatseam.invalid/?mode="+mode);
    await app.getByRole("heading",{name:mode==="setup"?"Set up ChatSeam":"Connected",exact:true}).waitFor();
    assert.equal(await app.locator("html").getAttribute("data-theme"),"dark");
  }
  async function take(name,modal=false,store=false){
    const target=app.locator(modal?"dialog[open]":".shell");
    await target.waitFor();
    await page.mouse.move(1,1);
    await page.evaluate(()=>document.fonts.ready);
    await page.waitForTimeout(170);
    const box=await target.boundingBox();
    assert(await target.evaluate(el=>el.scrollWidth<=el.clientWidth+1),name+" overflows");
    const clip={x:Math.floor(box.x),y:Math.floor(box.y),
      width:Math.ceil(box.width),height:Math.ceil(box.height)};
    const dir=store?path.join(root,"plugin/assets"):out;
    await page.screenshot({path:path.join(dir,name+".png"),clip,animations:"disabled"});
  }
  if (!process.argv.includes("--cover-only")) {
    await load();
    await take("overview",false,true);
    await button("Pair computer").click();
    await button("Start pairing").click();
    await button("Codes match").waitFor();
    await take("pairing-verification",true);
    await load();
    await tab("Projects");
    await button("Configure").click();
    await app.getByLabel("Local folder").blur();
    await take("project-settings",true);
    await button("Cancel").click();
    await tab("Settings");
    await take("settings");
    await tab("Conversations");
    await button("Open").waitFor();
    await take("conversation-browser");
    await button("Open").click();
    await button("Choose computer, Studio desktop").click();
    await take("devices",true,true);
    await app.getByRole("menuitemradio",{name:/Travel laptop/}).click();
    await button("Review handoff").click();
    await app.getByLabel("The original task has finished or stopped").check();
    await take("handoff-review",true);
    await load("conflict");
    await button("Review").click();
    await button("Keep local").waitFor();
    await take("conflict-review",true);
    await load("setup");
    await button("Enable ChatSeam").click();
    await app.locator("#deviceName").fill("Studio desktop");
    await app.locator("#deviceName").blur();
    await take("setup-consent",true);
    await load("prepared");
    await take("prepared-conversations");
    await load("desktop",382);
    await take("dashboard-mobile");
    await tab("Conversations");
    await button("Open").click();
    await button("Choose computer, Studio desktop").click();
    await take("device-selector-dark-mobile",true);
    await page.keyboard.press("Escape");
    await button("Versions").click();
    await button("Restore").waitFor();
    await take("versions-mobile",true);
  }
  if (!process.argv.includes("--panels-only")) {
    const {cover}=await import("./cover.mjs");
    await cover({page,bridge,root,out});
  }
  assert.deepEqual(errors,[]);
  console.log("PASS dark panel captures");
} finally {
  await browser.close();
}
