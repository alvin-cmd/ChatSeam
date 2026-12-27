// Run with Node 20+ and playwright-core. Set CHATSEAM_PLAYWRIGHT to a module path
// and CHATSEAM_BROWSER to the installed Chromium executable when needed.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import http from "node:http";
import path from "node:path";
import {createRequire} from "node:module";
import {fileURLToPath} from "node:url";
import {deflateSync} from "node:zlib";
// A small synthetic image makes the attachment preview visible in screenshots.
function sampleImage(){
 const w=120,h=68,pixels=Buffer.alloc((w*3+1)*h);
 const rect=(x,y,r,b,rgb)=>{for(let yy=y;yy<b;yy++)for(let xx=x;xx<r;xx++){const i=yy*(w*3+1)+1+xx*3;for(let c=0;c<3;c++)pixels[i+c]=rgb[c];}};
 rect(0,0,w,h,[228,238,235]);
 for(const x of [9,72]){
  rect(x,13,x+39,49,[64,91,85]);rect(x+2,15,x+37,46,[250,252,251]);
  rect(x+5,19,x+32,21,[151,175,167]);rect(x+5,26,x+15,42,[218,235,229]);
  rect(x+18,27,x+32,29,[83,125,111]);rect(x+18,33,x+29,35,[151,175,167]);
  rect(x+16,49,x+23,54,[64,91,85]);rect(x+10,54,x+29,56,[64,91,85]);
 }
 rect(51,30,69,32,[72,151,126]);rect(65,27,67,35,[72,151,126]);
 const crc=b=>{let n=0xffffffff;for(const x of b){n^=x;for(let k=0;k<8;k++)n=(n>>>1)^((n&1)?0xedb88320:0);}return (n^0xffffffff)>>>0;};
 const chunk=(type,data)=>{const t=Buffer.from(type),len=Buffer.alloc(4),sum=Buffer.alloc(4);len.writeUInt32BE(data.length);sum.writeUInt32BE(crc(Buffer.concat([t,data])));return Buffer.concat([len,t,data,sum]);};
 const ihdr=Buffer.alloc(13);ihdr.writeUInt32BE(w,0);ihdr.writeUInt32BE(h,4);ihdr[8]=8;ihdr[9]=2;
 return Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),chunk("IHDR",ihdr),chunk("IDAT",deflateSync(pixels)),chunk("IEND",Buffer.alloc(0))]).toString("base64");
}
const previewImage=sampleImage();
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..");
const require=createRequire(import.meta.url);
const {chromium}=require(process.env.CHATSEAM_PLAYWRIGHT||"playwright-core");
const html=await fs.readFile(path.join(root,"plugin/ui/dashboard.html"),"utf8");
const fixture={
 device:{id:"local",name:"Studio desktop"},
 status:{enabled:true,paused:false,state:"connected",lastSync:1798395600},
 devices:[
  {id:"laptop",name:"Travel laptop",kind:"laptop",state:"online",lastSync:1798395600},
  {id:"office",name:"Office desktop",kind:"desktop",state:"offline",lastSync:1798309200}
 ],
 settings:{conversations:true,projects:true,attachments:true,files:false,excludes:[]},
 projects:[{id:"p1",name:"Atlas",path:"C:\\Work\\Atlas",files:false}],
 conversations:[{id:"c1",title:"Atlas release plan",project:"Atlas",section:"Pinned",pinned:true,updatedAt:1798395600}],
 conflicts:[],pairing:null
};
let state=structuredClone(fixture),partialStatus=false,checkMode="normal";
const calls=[],checks=new Map(),prepared=new Set();
function action({action:a,...v}){
 calls.push({a,v});
 switch(a){
 case "status":if(partialStatus)return {status:{...state.status,refreshing:true}};break;
 case "enable":state.status.enabled=true;break;
 case "disable":state.status.enabled=false;state.devices=[];break;
 case "pause":state.status.paused=v.value;break;
 case "settings":Object.assign(state.settings,v.settings);break;
 case "project":Object.assign(state.projects.find(p=>p.id===v.id),v);break;
 case "pair":state.pairing={code:"58310429",expiresAt:1798395900};break;
 case "approve":assert.equal(v.code,"58310429");state.pairing=null;break;
 case "cancel_pair":state.pairing=null;break;
 case "disconnect":state.devices=state.devices.filter(d=>d.id!==v.id);break;
 case "resolve":state.conflicts=state.conflicts.filter(c=>c.id!==v.id);break;
 case "browse":return {...state,conversations:state.conversations.filter(c=>c.title.toLowerCase().includes((v.query||"").toLowerCase()))};
 case "open":return {...state,conversation:{id:v.id,title:"Atlas release plan",pending:true,images:[{mime:"image/png",data:previewImage},{mime:"image/svg+xml",data:"PHN2Zz48L3N2Zz4="}],messages:[{role:"user",text:"Review the release plan."},{role:"assistant",text:"The plan is ready for review."}]}};
 case "handoff_check":{
  if(checkMode==="missing")return {...state,handoff:{status:"blocked",ready:false,online:true,name:"Travel laptop",project:"p1",missing:true,files:false,message:"The project folder is missing on the destination."}};
  const key=v.id+":"+v.target,n=checks.get(key)||0;checks.set(key,n+1);
  if(prepared.has(key))return {...state,handoff:{status:"prepared",local:v.target==="local",threadId:"new-thread",message:"Open the saved copy in Codex."}};
  if(v.target==="laptop"&&n===0)return {...state,handoff:{status:"pending"}};
  return {...state,handoff:{status:"ready",ready:true,online:true,local:v.target==="local",name:v.target==="local"?"Studio desktop":"Travel laptop",project:"p1",path:v.target==="local"?"D:\\Work\\Atlas":null,dirty:v.target!=="local",differences:v.target!=="local",missing:false,files:false,message:"Review the saved workspace before preparing a copy."}};
 }
 case "handoff_prepare":{
  const key=v.id+":"+v.target;assert(checks.has(key),"Preparation requires a check");prepared.add(key);
  return {...state,handoff:v.target==="local"?{status:"prepared",local:true,threadId:"new-thread",message:"Open the saved copy in Codex."}:{status:"pending"}};
 }
 case "open_prepared":assert.equal(v.id,"new-thread");return {...state,message:"Opening Codex."};
 case "continue":return {...state,threadId:"new-thread",message:"Open the new conversation in Codex."};
 case "versions":return {...state,versions:Array.from({length:32},(_,i)=>({id:i.toString(16).padStart(64,"a"),createdAt:1798309200-i*3600,size:4108-i*80})),
  comparison:v.version==="compare"?{revision:"reviewed-1",alternatives:1,note:"First difference at message 3",local:{time:1798395600,size:4108,excerpt:"Move the launch to Thursday."},remote:{time:1798395200,size:4160,excerpt:"Keep the Friday launch date."}}:undefined};
 }
 return {...structuredClone(state),message:a==="sync"?"Synchronization requested.":undefined};
}
const host='<!doctype html><html><head><style>html,body,iframe{border:0;margin:0;width:100%;height:100%;display:block}</style></head><body><iframe title="ChatSeam" src="/dashboard"></iframe><script>window.addEventListener("message",async e=>{if(e.source!==document.querySelector("iframe").contentWindow)return;let m=e.data;if(m.jsonrpc!=="2.0"||m.id===undefined)return;let result;if(m.method==="ui/initialize")result={protocolVersion:"2026-01-26",hostContext:{theme:matchMedia("(prefers-color-scheme: dark)").matches?"dark":"light",styles:{variables:matchMedia("(prefers-color-scheme: dark)").matches?{"--color-background-primary":"#202222","--color-background-secondary":"#292c2c","--color-background-tertiary":"#343939","--color-text-primary":"#eff2f0","--color-text-secondary":"#a9b2af","--color-border-secondary":"#3c4140","--color-ring-primary":"#8bb8f4","--font-sans":"Segoe UI, Arial, sans-serif","--border-radius-md":"8px"}:{"--color-background-primary":"#ffffff","--color-background-secondary":"#f5f5f5","--color-background-tertiary":"#ececec","--color-text-primary":"#222222","--color-text-secondary":"#626262","--color-border-secondary":"#dedede","--color-ring-primary":"#568bd6","--font-sans":"Segoe UI, Arial, sans-serif","--border-radius-md":"8px"}}}};else if(m.method==="tools/call"){let r=await fetch("/action",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(m.params.arguments)});result={structuredContent:await r.json()};}e.source.postMessage({jsonrpc:"2.0",id:m.id,result},"*");});</script></body></html>';
const server=http.createServer(async(req,res)=>{
 if(req.url==="/dashboard"){res.setHeader("Content-Type","text/html; charset=utf-8");res.end(html);return;}
 if(req.url==="/action"&&req.method==="POST"){
  let data="";for await(const chunk of req)data+=chunk;
  try{res.setHeader("Content-Type","application/json");res.end(JSON.stringify(action(JSON.parse(data))));}
  catch(e){res.statusCode=500;res.end(JSON.stringify({error:e.message}));}return;
 }
 res.setHeader("Content-Type","text/html; charset=utf-8");res.end(host);
});
await new Promise(r=>server.listen(0,"127.0.0.1",r));
let browser;
try{
 browser=await chromium.launch({executablePath:process.env.CHATSEAM_BROWSER||"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",headless:true,args:["--disable-gpu"]});
 const page=await browser.newPage({viewport:{width:920,height:900},colorScheme:"light"});
 const errors=[];page.on("pageerror",e=>{errors.push(e.message);console.error("PAGE ERROR",e.message);});
 await page.goto("http://127.0.0.1:"+server.address().port);
 const frame=page.frameLocator("iframe");
 await frame.getByRole("heading",{name:"Connected",exact:true}).waitFor();
 const hostTheme=await page.locator("iframe").evaluate(el=>({tokens:el.contentDocument.documentElement.dataset.hostStyles,bg:el.contentWindow.getComputedStyle(el.contentDocument.body).backgroundColor}));
 assert.equal(hostTheme.tokens,"true","Host style tokens must be applied");
 assert.equal(hostTheme.bg,"rgb(255, 255, 255)");
 const shot=async(name)=>{if(process.argv.includes("--screenshots"))await page.waitForTimeout(250);if(process.argv.includes("--screenshots"))await page.screenshot({path:path.join(root,"docs/images",name+".png")});};
 await shot("dashboard-light");
 await page.locator("iframe").evaluate(el=>el.contentWindow.postMessage({jsonrpc:"2.0",method:"ui/notifications/host-context-changed",params:{theme:"dark",styles:{variables:{"--color-background-primary":"#171717","--color-text-primary":"#eeeeee"}}}},"*"));
 await page.waitForFunction(()=>document.querySelector("iframe").contentDocument.documentElement.dataset.theme==="dark");
 assert.equal(await page.locator("iframe").evaluate(el=>el.contentWindow.getComputedStyle(el.contentDocument.body).backgroundColor),"rgb(23, 23, 23)");
 assert.equal(await frame.locator(".statusline").evaluate(el=>getComputedStyle(el).backgroundColor),"rgb(41, 44, 44)","A partial dark theme must retain dark secondary surfaces");
 await page.reload();
 await frame.getByRole("heading",{name:"Connected",exact:true}).waitFor();
 await frame.getByRole("button",{name:"Pause",exact:true}).click();
 await frame.getByRole("button",{name:"Resume",exact:true}).waitFor();
 await frame.getByRole("button",{name:"Resume",exact:true}).click();
 await frame.getByRole("button",{name:"Pair computer"}).click();
 await frame.getByRole("button",{name:"Start pairing"}).click();
 await frame.getByText("58310429",{exact:true}).waitFor();
 await shot("pairing-verification");
 await frame.getByRole("button",{name:"Codes match"}).click();
 await frame.getByRole("dialog").waitFor({state:"hidden"});
 assert(calls.some(x=>x.a==="approve"&&x.v.code==="58310429"));
 await frame.getByRole("tab",{name:"Projects"}).click();
 await frame.getByRole("button",{name:"Configure"}).click();
 await shot("project-settings");
 await frame.getByLabel("Local folder").fill("D:\\Projects\\Atlas");
 await frame.getByLabel("Synchronize files for this project").check();
 await frame.getByRole("button",{name:"Save",exact:true}).click();
 await frame.getByRole("heading",{name:"Allow project file synchronization?"}).waitFor();
 await frame.getByRole("button",{name:"Enable and save"}).click();
 await frame.getByRole("dialog").waitFor({state:"hidden"});
 assert(calls.some(x=>x.a==="project"&&x.v.files===true));
 assert(calls.some(x=>x.a==="settings"&&x.v.settings?.files===true));
 await frame.getByRole("tab",{name:"Conversations"}).click();
 await frame.getByRole("button",{name:"Open",exact:true}).click();
 await frame.getByText("Review the release plan.").waitFor();
 await frame.getByText("Newer turns are saved in ChatSeam.",{exact:false}).waitFor();
 assert.equal(await frame.locator(".previews img").count(),1);
 await shot("conversation-browser");
 await frame.getByRole("button",{name:"Versions"}).click();
 await frame.getByText("Conversation versions").waitFor();
 await frame.getByRole("button",{name:"Close",exact:true}).click();
 await frame.getByRole("button",{name:"Open",exact:true}).click();
 await frame.getByRole("button",{name:"Choose computer, Studio desktop"}).click();
 await frame.getByRole("menuitemradio",{name:/Office desktop/}).isDisabled().then(v=>assert(v,"Offline device must be disabled"));
 await shot("device-selector");
 await page.keyboard.press("Escape");
 await frame.getByRole("menu").waitFor({state:"hidden"});
 await frame.getByRole("button",{name:"Choose computer, Studio desktop"}).click();
 await frame.getByRole("menuitemradio",{name:/Travel laptop/}).click();
 await frame.getByRole("button",{name:"Review handoff"}).click();
 await frame.getByRole("heading",{name:"Review handoff"}).waitFor();
 await frame.getByText("Workspace differences",{exact:true}).waitFor();
 assert(!calls.some(x=>x.a==="handoff_prepare"),"Preflight must not prepare a copy");
 assert(await frame.getByRole("button",{name:"Prepare copy"}).isDisabled(),"Confirm the original task is idle");
 await frame.getByLabel("The original task has finished or stopped").check();
 await shot("handoff-review");
 await frame.getByRole("button",{name:"Prepare copy"}).click();
 await frame.getByRole("heading",{name:"Copy prepared"}).waitFor();
 assert.equal(await frame.getByRole("button",{name:"Open in Codex"}).count(),0,"Remote copies must be opened on the destination");
 await shot("handoff-remote-ready");
 await frame.getByRole("button",{name:"Done"}).click();
 await frame.getByRole("button",{name:"Open",exact:true}).click();
 await frame.getByRole("button",{name:"Continue in Codex"}).click();
 await frame.getByRole("heading",{name:"Review handoff"}).waitFor();
 await frame.getByLabel("The original task has finished or stopped").check();
 await frame.getByRole("button",{name:"Prepare copy"}).click();
 await frame.getByRole("heading",{name:"Copy prepared"}).waitFor();
 assert(!calls.some(x=>x.a==="open_prepared"),"Opening must be explicit");
 await frame.getByRole("button",{name:"Open in Codex"}).click();
 await frame.getByRole("dialog").waitFor({state:"hidden"});
 assert(calls.some(x=>x.a==="open_prepared"&&x.v.id==="new-thread"));
 await frame.getByRole("button",{name:"Open",exact:true}).click();
 await frame.getByRole("button",{name:"Choose computer, Studio desktop"}).click();
 await frame.getByRole("menuitemradio",{name:/Travel laptop/}).click();
 checkMode="missing";
 await frame.getByRole("button",{name:"Review handoff"}).click();
 await frame.getByText("Missing workspace",{exact:true}).waitFor();
 assert(await frame.getByRole("button",{name:"Prepare copy"}).isDisabled());
 await frame.getByRole("button",{name:"Project settings"}).click();
 await frame.getByRole("heading",{name:"Projects",exact:true}).waitFor();
 checkMode="normal";
 await frame.getByRole("tab",{name:"Conversations"}).click();
 await frame.getByRole("searchbox",{name:"Search conversations"}).fill("unmatched");
 await frame.getByText("No conversations found").waitFor();
 await frame.getByRole("tab",{name:"Settings"}).click();
 await shot("settings");
 await frame.getByText("Advanced settings").click();
 await frame.getByRole("button",{name:"Edit"}).click();
 await frame.getByLabel("Custom patterns").fill("*.tmp\nscratch/**");
 await frame.getByRole("button",{name:"Save",exact:true}).click();
 await frame.getByRole("dialog").waitFor({state:"hidden"});
 assert(calls.some(x=>x.a==="settings"&&x.v.settings?.excludes?.length===2));
 state=structuredClone(fixture);
 state.conflicts=[{id:"c1",title:"Atlas release plan",kind:"Conversation"}];
 await page.reload();
 await frame.getByRole("button",{name:"Review"}).click();
 await frame.getByRole("heading",{name:"Review conflict"}).waitFor();
 await frame.getByText("Move the launch to Thursday.").waitFor();
 await frame.getByText("Keep the Friday launch date.").waitFor();
 await shot("conflict-review");
 await frame.getByRole("button",{name:"Keep local"}).click();
 await frame.getByRole("dialog").waitFor({state:"hidden"});
 assert(calls.some(x=>x.a==="resolve"&&x.v.choice==="local"&&x.v.version==="reviewed-1"));
 state.status.enabled=false;
 await page.reload();
 await frame.getByRole("button",{name:"Enable ChatSeam"}).click();
 await frame.getByRole("heading",{name:"Enable ChatSeam"}).waitFor();
 await shot("setup-consent");
 await frame.getByRole("button",{name:"Enable",exact:true}).click();
 await frame.getByRole("dialog").waitFor({state:"hidden"});
 assert(state.status.enabled);
 state=structuredClone(fixture);
 await page.emulateMedia({colorScheme:"dark"});
 await page.reload();
 await frame.getByRole("heading",{name:"Connected",exact:true}).waitFor();
 await shot("dashboard-dark");
 await page.setViewportSize({width:390,height:780});
 await page.reload();
 await frame.getByRole("heading",{name:"Connected",exact:true}).waitFor();
 await shot("dashboard-mobile");
 const overflow=await page.locator("iframe").evaluate(el=>({width:el.clientWidth,body:el.contentDocument.documentElement.scrollWidth}));
 assert(overflow.body<=overflow.width,"Mobile view overflows");
 await page.setViewportSize({width:320,height:780});
 await page.reload();
 await frame.getByRole("tab",{name:"Conversations"}).click();
 await frame.getByRole("button",{name:"Open",exact:true}).click();
 await frame.getByRole("button",{name:"Choose computer, Studio desktop"}).click();
 await frame.getByRole("menuitemradio",{name:/Office desktop/}).isDisabled().then(v=>assert(v));
 await shot("device-selector-dark-mobile");
 const menuBounds=await frame.getByRole("menu").evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth}));
 assert(menuBounds.scroll<=menuBounds.width,"Device menu overflows at 320px");
 await page.keyboard.press("ArrowDown");
 await page.keyboard.press("Enter");
 await frame.getByRole("button",{name:"Choose computer, Travel laptop"}).waitFor();
 await frame.getByRole("button",{name:"Close",exact:true}).click();
 await page.setViewportSize({width:280,height:780});
 await page.reload();
 await frame.getByRole("heading",{name:"Connected",exact:true}).waitFor();
 const narrow=await page.locator("iframe").evaluate(el=>({width:el.clientWidth,body:el.contentDocument.documentElement.scrollWidth}));
 assert(narrow.body<=narrow.width,"Narrow view overflows");
 await frame.getByRole("tab",{name:"Conversations"}).click();
 await frame.getByRole("button",{name:"Open",exact:true}).click();
 await frame.getByRole("button",{name:"Versions"}).click();
 await frame.getByRole("heading",{name:"Conversation versions"}).waitFor();
 const dialogSize=await frame.locator(".version-list").evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth,client:el.clientHeight,height:el.scrollHeight}));
 assert(dialogSize.scroll<=dialogSize.width,"Version dialog overflows horizontally");
 assert(dialogSize.height>dialogSize.client,"Long version list must scroll");
 await shot("versions-mobile");
 await frame.getByRole("button",{name:"Restore",exact:true}).first().click();
 await frame.getByRole("heading",{name:"Restore this version?"}).waitFor();
 await frame.getByRole("button",{name:"Restore",exact:true}).click();
 await frame.getByRole("dialog").waitFor({state:"hidden"});
 assert(calls.some(x=>x.a==="restore"));
 state=structuredClone(fixture);
 state.handoffs=[{id:"incoming",title:"Prepared Atlas",threadId:"new-thread",message:"A saved copy is ready."}];
 state.currentThreadId="c1";
 await page.setViewportSize({width:920,height:900});
 await page.reload();
 await frame.getByRole("heading",{name:"Prepared conversations"}).waitFor();
 await frame.getByRole("heading",{name:"Current conversation"}).waitFor();
 await shot("prepared-conversations");
 await frame.getByRole("button",{name:"Details"}).click();
 await frame.getByRole("heading",{name:"Copy prepared"}).waitFor();
 assert.equal(await frame.getByRole("button",{name:"Open in Codex"}).count(),1);
 await frame.getByRole("button",{name:"Done"}).click();
 partialStatus=true;
 await page.locator("iframe").evaluate(el=>el.contentDocument.dispatchEvent(new Event("visibilitychange")));
 await page.waitForTimeout(300);
 await frame.getByRole("tab",{name:"Projects"}).click();
 await frame.getByRole("heading",{name:"Atlas"}).waitFor();
 partialStatus=false;
 assert.deepEqual(errors,[]);
 console.log("UI integration passed",calls.length,"tool calls");
}finally{await browser?.close();server.close();}
