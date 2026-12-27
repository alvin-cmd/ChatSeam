// Render the MCP resource with an in-process test host. No UI test server is exposed.
// This uses the bundled binary, a pair of disposable profiles and Codex CLI.
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {once} from "node:events";
import fs from "node:fs/promises";
import path from "node:path";
import {createInterface} from "node:readline";
import {fileURLToPath} from "node:url";
import {chromium} from "playwright-core";

const root=fileURLToPath(new URL("../",import.meta.url));
const exe=path.resolve(process.argv[2]||path.join(root,"plugin/bin/chatseam.exe"));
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
    const out=path.join(root,"target","panel-frames");
    await fs.mkdir(out,{recursive:true});
    const host='<!doctype html><style>html,body,iframe{border:0;margin:0;width:100%;height:100%;display:block}</style><iframe src="/panel"></iframe>' +
    '<script>addEventListener("message",async e=>{const m=e.data;if(e.source!==document.querySelector("iframe").contentWindow||!m?.id)return;'+
    'const result=m.method==="ui/initialize"?{protocolVersion:"2026-01-26",hostContext:{theme:"light"}}:await window.callPlugin(m.params);'+
    'e.source.postMessage({jsonrpc:"2.0",id:m.id,result},e.origin);});</script>';
    browser=await chromium.launch({executablePath:process.env.CHATSEAM_BROWSER||"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",headless:true});
    const page=await browser.newPage({viewport:{width:720,height:740},locale:"en-US"});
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
    const capture=async n=>{
        await page.waitForTimeout(300);
        await page.screenshot({path:path.join(out,String(n)+".png")});
    };
    await frame.getByRole("heading",{name:"Current conversation"}).waitFor();
    await capture(1);
    await button("View").click();
    await frame.getByText("Remember the release name is Harbor.",{exact:true}).waitFor();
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
    assert.deepEqual(await rpc({verify:true}),{verified:true});
    assert.deepEqual(errors,[]);
    console.log("PASS actual packaged panel, paired helpers, workspace review and destination Codex turn");
} finally {
    await browser?.close();
    lab.stdin.end();
    const [code]=await exited;
    assert.equal(code,0);
}
