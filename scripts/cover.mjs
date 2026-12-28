// The devices are a cover illustration. Both screens run dashboard.html in the
// same test host used for the gallery. No screenshot is stretched into a mock UI.
import path from "node:path";
import fs from "node:fs/promises";

export async function cover({page, bridge, root, out}) {
  const logo=(await fs.readFile(path.join(root,"plugin/assets/sidebar.svg"),"utf8"))
    .replace('width="16" height="16"', 'width="54" height="54"').replace("1.25","1.45");
  const styles=`
    *{box-sizing:border-box}
    body{margin:0;background:transparent;-webkit-font-smoothing:antialiased;}
    main{position:relative;width:960px;height:316px;overflow:hidden;background:#101112;
      border:1px solid #303134;border-radius:15px;color:#fafafa}
    header{position:absolute;left:48px;top:50%;transform:translateY(-51%);z-index:3}
    h1{font:700 55px/1 "Arial Nova",Arial,sans-serif;letter-spacing:-2.7px;display:flex;
      align-items:center;gap:12px;margin:0}
    h1 svg{color:#f7f8f8;flex:none;margin-top:3px}
    p{margin:15px 0 0 3px;color:#c6c7cb;font:400 24px/1.26 "Segoe UI","Arial",sans-serif;
      letter-spacing:-.55px}
    .set{position:absolute;right:32px;top:32px;width:505px;height:255px}
    .set:before{content:"";position:absolute;inset:-56px -45px -35px -130px;
      background:radial-gradient(ellipse at 60% 48%,#343638 0%,#1b1d1e 42%,#10111200 73%)}
    .studio{width:374px;height:254px;position:absolute;left:0;top:0;}
    .stand{position:absolute;bottom:2px;left:151px;width:72px;height:57px;
      clip-path:polygon(5% 0,95% 0,100% 100%,0 100%);
      background:linear-gradient(to bottom,#424447 15%,#6b6d70 68%,#929497 93%,#b1b2b4)}
    .stand:before{content:"";position:absolute;inset:0;background:linear-gradient(100deg,#fff1,transparent 65%,#0002)}
    .foot{width:115px;height:4px;position:absolute;bottom:0;left:129px;
      background:linear-gradient(#cfd0d2,#85888a 36%,#48494b 78%,#303132);
      border-radius:1px 1px 2px 2px;box-shadow:0 2px 5px #000b}
    .shadow{position:absolute;left:63px;width:270px;bottom:-6px;height:13px;
      background:radial-gradient(ellipse at center,#000b,transparent 71%);filter:blur(1px)}
    .screen{position:absolute;top:0;left:0;width:374px;height:216px;
      background:linear-gradient(128deg,#a4a6a8,#6d7071 20%,#2c3032 60%,#6d7072);
      padding:1px;border-radius:9px;overflow:hidden;box-shadow:0 6px 12px #0005}
    .glass{width:100%;height:100%;background:#070708;border-radius:8px;
      padding:6px;position:relative}
    .display{width:100%;height:100%;position:relative;overflow:hidden;background:#212121;}
    iframe{width:750px;height:420px;display:block;border:0;transform-origin:top left;transform:scale(.48)}
    .camera{position:absolute;top:2.5px;left:50%;background:#19191c;border-radius:50%;width:2px;height:2px;}
    .portable{position:absolute;right:0;bottom:-3px;width:249px;height:153px}
    .portable .screen{left:15px;width:219px;height:147px;border-radius:7px;box-shadow:-6px 2px 17px #0007}
    .portable .glass{padding:4px 3px 6px;border-radius:6px}
    .portable .display{border-radius:3px 3px 0 0}
    .portable iframe{transform:scale(.3246);width:650px;height:416px}
    .portable .camera{top:1.55px;width:1.5px;height:1.5px}
    .base{position:absolute;bottom:0;left:0;height:7px;width:100%;
      background:linear-gradient(90deg,#616365,#e1e3e5 1%,#87898c 3.5%,#abadaf 9%,#bcbec0 13%,#a1a3a6 87%,#b7b9ba 96%,#77797a 98.5%,#d1d2d3);
      border-top:1px solid #ddd;border-radius:1px 1px 12px 12px / 1px 1px 8px 8px;overflow:hidden}
    .base:before{content:"";position:absolute;top:-1px;left:40%;width:20%;height:3.5px;
      background:linear-gradient(90deg,#696969,#909294 11%,#aaa 85%,#6d6f70);
      border-radius:0 0 6px 6px;box-shadow:0 .45px #fff9}
    .base:after{content:"";position:absolute;inset:0;background:linear-gradient(transparent 27%,#0002 50%,#000a 99%)}
    .portable .shadow{left:-19px;bottom:-8px;width:291px;height:18px}
    @media(max-width:600px){
      main{width:408px;height:372px}
      header{top:40px;left:0;width:100%;transform:none;text-align:center}
      h1{justify-content:center;font-size:43px;letter-spacing:-2.3px;gap:9px}
      h1 svg{width:41px;height:41px}
      p{font-size:20px;letter-spacing:-.5px;margin:10px 0 0}
      .set{transform-origin:0 0;transform:scale(.707);top:156px;left:25px}
    }`;
  const screen=mode=>'<div class="shadow"></div><div class="screen"><div class="glass">'+
    '<div class="camera"></div><div class="display"><iframe name="'+mode+'" src="https://chatseam.invalid/panel"></iframe></div></div></div>';
  for (const mobile of [false,true]) {
    const width=mobile?408:960,height=mobile?372:316;
    await page.setViewportSize({width,height});
    await page.goto("about:blank");
    await page.setContent('<!doctype html><meta charset="utf-8"><style>'+styles+'</style>'+bridge+
      '<main><header><h1>'+logo+'ChatSeam</h1><p>Pick up where you left off.</p></header>'+
      '<div class="set"><div class="studio"><div class="stand"></div><div class="foot"></div>'+
      screen("cover-desktop")+'</div><div class="portable">'+screen("cover-laptop")+'<div class="base"></div></div></div></main>');
    for (const id of ["cover-desktop","cover-laptop"]) {
      const ui=page.frameLocator('iframe[name="'+id+'"]');
      await ui.getByRole("heading",{name:"Connected",exact:true}).waitFor();
      await ui.getByRole("tab",{name:"Conversations"}).click();
      await ui.getByText("Handle a held replay key",{exact:true}).waitFor();
    }
    await page.mouse.move(1,1);
    await page.waitForTimeout(200);
    await page.screenshot({path:path.join(out,mobile?"cover-mobile.png":"cover.png"),omitBackground:true});
  }
}
