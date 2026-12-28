// Render the MCP resource with an in-process test host. No UI test server is exposed.
// This uses the bundled binary, a pair of disposable profiles and Codex CLI.
import assert from "node:assert/strict";
import {spawn, spawnSync} from "node:child_process";
import {once} from "node:events";
import fs from "node:fs/promises";
import path from "node:path";
import {createInterface} from "node:readline";
import {fileURLToPath} from "node:url";
import {chromium} from "playwright-core";

const root=fileURLToPath(new URL("../",import.meta.url));
const args=process.argv.slice(2);
const demo=args.includes("--demo");
const exe=path.resolve(args.find(a=>!a.startsWith("--"))||path.join(root,"plugin/bin/chatseam.exe"));
const lab=spawn("python",["-u","scripts/panel-lab.py",exe],
    {cwd:root,windowsHide:true,stdio:["pipe","pipe","inherit"]});
const exited=once(lab,"exit");
const lines=createInterface({input:lab.stdout})[Symbol.asyncIterator]();
const next=async()=>{
    const {value,done}=await lines.next();
    if(done) throw Error("The lab stopped before the test completed.");
    return JSON.parse(value);
};
let browser;
try {
    const html=await next();
    assert.equal(html,await fs.readFile(path.join(root,"plugin/ui/dashboard.html"),"utf8"));
    const frameRoot=path.join(root,"target","panel-frames");
    await fs.mkdir(frameRoot,{recursive:true});
    const out=demo?await fs.mkdtemp(path.join(frameRoot,"dark-demo-")):frameRoot;
    const host='<!doctype html><style>html,body,iframe{border:0;margin:0;width:100%;height:100%;display:block}</style><iframe src="/panel"></iframe>' +
    '<script>addEventListener("message",async e=>{const m=e.data;if(e.source!==document.querySelector("iframe").contentWindow||!m?.id)return;'+
    'const result=m.method==="ui/initialize"?{protocolVersion:"2026-01-26",hostContext:{theme:"dark"}}:await window.callPlugin(m.params);'+
    'e.source.postMessage({jsonrpc:"2.0",id:m.id,result},e.origin);});</script>';
    browser=await chromium.launch({executablePath:process.env.CHATSEAM_BROWSER||"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",headless:true});
    const page=await browser.newPage({viewport:{width:480,height:540},locale:"en-US",colorScheme:"dark"});
    const errors=[];
    page.on("pageerror",err=>errors.push(err.message));
    await page.route("**/*",route=>{
        const url=new URL(route.request().url());
        if(url.hostname!=="chatseam.invalid")return route.abort();
        return route.fulfill({contentType:"text/html; charset=utf-8",body:url.pathname==="/panel"?html:host});
    });
    let pending=Promise.resolve();
    const rpc=params=>pending=pending.then(async()=>{
        lab.stdin.write(JSON.stringify(params)+"\n");
        return next();
    });
    await page.exposeBinding("callPlugin",(_,params)=>rpc(params));
    await page.goto("https://chatseam.invalid/");
    const frame=page.frameLocator("iframe");
    const button=name=>frame.getByRole("button",{name,exact:true});
    const captures=[];
    const capture=async n=>{
        if(!demo)return;
        await page.waitForTimeout(300);
        const name=String(n)+".png";
        await page.screenshot({path:path.join(out,name),animations:"disabled"});
        captures.push(name);
    };
    await frame.getByRole("heading",{name:"Current conversation"}).waitFor();
    await capture(1);
    await button("View").click();
    await frame.getByText("The release name is Harbor. Draft a short Windows QA handoff.",{exact:true}).waitFor();
    await capture(2);
    await button("Choose computer, Studio desktop").click();
    const laptop=frame.getByRole("menuitemradio",{name:/Travel laptop/});
    await laptop.waitFor();
    assert(await laptop.isEnabled());
    await capture(3);
    await laptop.click();
    await capture(4);
    await button("Review handoff").click();
    await frame.getByRole("heading",{name:"Review handoff"}).waitFor();
    assert(await button("Prepare copy").isDisabled());
    await frame.getByLabel("The original task has finished or stopped").check();
    await capture(5);
    await button("Prepare copy").click();
    await frame.getByRole("heading",{name:"Copy prepared"}).waitFor();
    assert.equal(await button("Open in Codex").count(),0);
    await capture(6);
    if(demo){
        const destination=await rpc({viewDestination:true});
        assert(destination.destination&&/^[a-f0-9-]{36}$/.test(destination.threadId));
        await page.reload();
        await frame.getByRole("heading",{name:"Prepared conversations"}).waitFor();
        await capture(7);
        await button("Details").click();
        await frame.getByRole("heading",{name:"Copy prepared"}).waitFor();
        await capture(8);
        await button("Done").click();
        await frame.getByRole("tab",{name:"Conversations"}).click();
        await frame.locator('button[data-action="open"][data-id="t:'+destination.threadId+'"]').click();
        await frame.getByText("The release name is Harbor. Draft a short Windows QA handoff.",{exact:true}).waitFor();
        await capture(9);
    }
    assert.deepEqual(await rpc({verify:true}),{verified:true});
    assert.deepEqual(errors,[]);
    if(demo){
        // Encode the actual dark panel captures. No generated UI or image composition.
        const concat=captures.map((name,i)=>"file '"+name+"'\nduration "+[2.5,4,3,2,4,3,3,3,4][i]).join("\n")+
            "\nfile '"+captures.at(-1)+"'\n";
        await fs.writeFile(path.join(out,"frames.txt"),concat);
        const target=path.join(out,"device-switch.gif");
        const encoding=spawnSync(process.env.CHATSEAM_FFMPEG||"ffmpeg",[
            "-hide_banner","-loglevel","error","-y","-f","concat","-safe","0",
            "-i",path.join(out,"frames.txt"),"-filter_complex_threads","1",
            "-filter_complex","[0:v]split[a][b];[a]palettegen=stats_mode=full[p];[b][p]paletteuse=dither=sierra2_4a",
            "-fps_mode","vfr","-loop","0",target
        ],{encoding:"utf8",timeout:60000});
        if(encoding.error||encoding.status!==0)throw Error(encoding.error?.message||encoding.stderr||"GIF encoding failed");
        await fs.copyFile(target,path.join(root,"docs/images/device-switch.gif"));
        console.log("PASS",captures.length,"dark MCP panel captures encoded to docs/images/device-switch.gif");
    }
    console.log("PASS actual packaged panel, paired helpers, workspace review and destination Codex turn");
} finally {
    await browser?.close();
    lab.stdin.end();
    const [code]=await exited;
    assert.equal(code,0);
}
