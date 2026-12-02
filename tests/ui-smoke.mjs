import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {createServer} from 'node:http';
import {setTimeout as delay} from 'node:timers/promises';
assert.ok(process.env.PANDORA_TEST_URL,'Une installation de test isolée est requise');
const profile=await mkdtemp(join(tmpdir(),'pandora-discord-browser-'));
const browser=spawn(process.env.EDGE || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',['--headless=new','--no-first-run','--disable-background-mode','--remote-debugging-port=0','--user-data-dir='+profile,'about:blank'],{windowsHide:true,stdio:'ignore'});
let socket;
try {
 let port;for(let n=0;n<100&&!port;n++){try{port=(await readFile(join(profile,'DevToolsActivePort'),'utf8')).split('\n')[0]}catch{await delay(100)}}
 const pages=await (await fetch('http://127.0.0.1:'+port+'/json/list')).json();
 socket=new WebSocket(pages.find(p=>p.type==='page').webSocketDebuggerUrl);await new Promise(ok=>socket.onopen=ok);
 let id=0;const waiting=new Map();socket.onmessage=e=>{const m=JSON.parse(e.data);waiting.get(m.id)?.(m)};
 const call=(method,params={})=>new Promise((ok,no)=>{const i=++id;const timer=setTimeout(()=>no(Error(method)),6000);waiting.set(i,m=>{clearTimeout(timer);waiting.delete(i);m.error?no(Error(m.error.message)):ok(m.result)});socket.send(JSON.stringify({id:i,method,params}))});
 const js=async expression=>{const r=await call('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||expression);return r.result.value};
 await call('Page.navigate',{url:process.env.PANDORA_TEST_URL});for(let i=0;i<60 && !await js("document.querySelector('input[type=password]')!==null");i++)await delay(100);
 assert.equal(await js("document.querySelectorAll('input[type=password]').length"),2);
 // Exercise the UI with fixtures in this isolated tab. No real guild or billing mutation.
 await js(`(async()=>{const old=window.fetch;const fixture={status:{discord:true,gateway:'Connecté · Pandora'},guilds:[{id:'123',name:'Serveur de test',approximate_member_count:137},{id:'124',name:'Second serveur',approximate_member_count:76}],overview:{spent:4.375,reserved:0.05,budget:30,ranks:[{role:'1234567890123456789',xp:20}]},config:await (await old('/api',{method:'POST',headers:{'Content-Type':'application/json','x-pandora-admin':'local'},body:JSON.stringify({action:'config',guild:'123'})})).json(),channels:[{id:'456',name:'accueil',type:0},{id:'457',name:'atelier',type:0}],roles:[{id:'1234567890123456789',name:'Habitué'}],twitch_status:{message:'En direct',target:{login:'exemple',channel:'456'},connected:false},welcome_test_owner:{user:{id:'42',username:'Staff'}},history:[{user:'42',name:'Panda',status:'publié',usd:0.035,day:'2026-11-22',channel:'456',message:'99',prompt:'Paysage'}]};window.fetch=async(url,opts)=>{const q=JSON.parse(opts.body);if(q.action==='image_dashboard')return Response.json({spent:.035,pending:0,days:[['2026-11-22',{count:1,cost:.035}]],people:[['42',{name:'Panda',count:1,cost:.035}]],first:{rows:fixture.history,next:null}});if(q.action==='overview' && q.guild==='124')return Response.json({spent:0,reserved:0,budget:14,ranks:[]});if(q.action==='save'){fixture.config=q.config;return Response.json(true)}if(q.action==='twitch_target'||q.action==='twitch_message')return Response.json(true);if(q.action in fixture)return Response.json(fixture[q.action]);if(['visual_catalog','visual_upload','visual_reset'].includes(q.action))return old(url,opts);throw Error(q.action)};await bootstrap();})()`);
 const until=async expression=>{
   for(let i=0;i<60;i++){if(await js(expression))return;await delay(30)}
   assert.fail(expression);
 };
 const apiUrl=new URL('/api',process.env.PANDORA_TEST_URL);
 const local=await fetch(apiUrl,{method:'POST',headers:{Origin:apiUrl.origin,'Content-Type':'application/json','x-pandora-admin':'local'},body:JSON.stringify({action:'overview',guild:'123'})});
 assert.equal(local.status,200);
 const totals=await local.json();assert.deepEqual([totals.spent,totals.reserved],[0,0]);assert.ok(Array.isArray(totals.ranks));
 assert.equal(await js("main.dataset.page"),'Console');
 assert.equal(await js("main.querySelector('[data-gateway]').textContent"),'En ligne');
 assert.deepEqual(await js("[...main.querySelectorAll('dd')].map(e=>e.textContent)"),['≈ 137','2','1']);
 assert.equal(await js("main.querySelector('.ladder').textContent"),'Habitué');
 assert.equal(await js("main.querySelector('meter').value"),4.375);
 await js("picker.value='124';picker.dispatchEvent(new Event('change'))");
 await until("main.querySelector('meter')?.max===14");
 assert.equal(await js("main.querySelector('dd').textContent"),'≈ 76');
 assert.equal(await js("main.querySelector('.ladder').textContent"),'');
 await js("picker.value='123';picker.dispatchEvent(new Event('change'))");
 await until("main.querySelector('meter')?.max===30");
 const positions="Array.from(main.querySelectorAll('.tile-face canvas'),e=>e.toDataURL())";
 await call("Emulation.setDeviceMetricsOverride",{width:1440,height:900,deviceScaleFactor:1,mobile:false});
 await js("new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))");
 const sky=()=>js("getComputedStyle(document.body,'::after').transform");
 const mascotX=()=>js("document.querySelector('.mascot-lane span').getBoundingClientRect().left");
 const restingX=await mascotX();
 let hopped=false;
 for(let i=0;i<75 && !hopped;i++){await delay(100);hopped=Math.abs(await mascotX()-restingX)>2}
 assert.ok(hopped,'La mascotte se déplace au repos');
 const firstSky=await sky();
 const initial=await js(positions);await delay(380);const moved=await js(positions);
 assert.notEqual(await sky(),firstSky,'Déplacement des étoiles');
 assert.ok(await js("document.querySelector('.scan-screen').getBoundingClientRect().top<main.querySelector('h1').getBoundingClientRect().top && document.querySelector('.scan-screen').getBoundingClientRect().bottom>=Math.min(innerHeight,main.querySelector('.module-grid').getBoundingClientRect().bottom)"),'Balayage du titre aux modules');
 assert.equal(moved.length,6);moved.forEach((p,i)=>assert.notEqual(p,initial[i],"Icône immobile "+i));
 for(const [width,height] of [[1440,900],[900,1500],[2540,1260],[390,844]]){
   await call("Emulation.setDeviceMetricsOverride",{width,height,deviceScaleFactor:1,mobile:false});
   await until("main.querySelectorAll('.tile-hull .hull-front[d]').length===6");
   await js("new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))");
   assert.ok(await js("document.documentElement.scrollWidth<=innerWidth && document.querySelector('.projection').getBoundingClientRect().bottom>=innerHeight-45"),"Surface "+width);
   assert.ok(await js("[...main.querySelectorAll('.module-tile')].every(a=>a.clientHeight>55 && a.clientWidth>100)"));
   if(width===1440||width===900){
     const png=await call('Page.captureScreenshot',{format:'png'});
     await writeFile(join(tmpdir(),'pandora-discord-console-'+width+'.png'),Buffer.from(png.data,'base64'));
   }
 }
 await call("Emulation.setDeviceMetricsOverride",{width:1280,height:800,deviceScaleFactor:1,mobile:false});
 // Hold the network response open to verify the order of the real navigation.
 const motion=await js(`(()=>{
   const previous=window.fetch;window.fetch=(url,opts)=>{
     if(JSON.parse(opts.body).action==='image_dashboard'){window.fetch=previous;return new Promise(resolve=>{window.releaseHistory=()=>resolve(previous(url,opts))})}
     return previous(url,opts)
   };
   const a=main.querySelector('[href="#image-gen"]');a.click();
   return [main.dataset.page,document.querySelector('.projection').getAnimations().length,!!window.releaseHistory];
 })()`);
 assert.deepEqual(motion,['Console',0,true]);
 const zoom=await js(`new Promise(resolve=>{
   releaseHistory();
   function sample(){
     const panel=document.querySelector('.projection'), animation=panel.getAnimations()[0];
     if(!animation)return requestAnimationFrame(sample);
     resolve([main.dataset.page,main.textContent.includes('Panda'),!!main.querySelector('.module-body input'),
       animation.effect.target.contains(main.querySelector('h1')),animation.effect.getKeyframes()[0].transform,animation.effect.getTiming().duration]);
   }
   requestAnimationFrame(sample);
 })`);
 assert.deepEqual(zoom.slice(0,4),['Image Gen',true,true,true]);
 assert.ok(await js("(()=>{const bounds=s=>document.querySelector(s).getBoundingClientRect(),l=bounds('.mascot-lane');return l.left>=bounds('h1').right && l.right<=bounds('.page-head>.orb-icon').left+1})()"),'Piste entre le titre et le pictogramme');
 assert.notEqual(zoom[4],'none');assert.equal(zoom[5],290);
 await until("!document.querySelector('.projection').getAnimations().length");
 await js("window.history.back()");await until("main.dataset.page==='Console' && main.querySelector('meter')?.value===4.375");
 await js("main.querySelector('[href=\"#twitch\"]').click();main.querySelector('[href=\"#commandes\"]').click()");
 await until("main.dataset.page==='Commandes' && !main.querySelector('.loading') && !document.querySelector('.projection').getAnimations().length");
 for(const [t,expected] of [['Image Gen','Panda'],['XP et rôles','Progression'],['Accueil','bienvenue']]){
 await js('tab='+JSON.stringify(t)+';render()');assert.ok((await js("document.querySelector('main').innerText")).includes(expected));}
 const open=async name=>js("tab="+JSON.stringify(name)+";render()");
 const click=async name=>js("[...main.querySelectorAll('button')].find(e=>e.textContent==="+JSON.stringify(name)+").click()");
 await open('Accueil');assert.equal(await js("main.querySelectorAll('.asset').length"),20);
 const thumbnailURL=await js("main.querySelector('.asset img').src");
 assert.ok(thumbnailURL.includes('/previews/'));
 await js("main.querySelector('.asset img').decode()");
 assert.equal(await js("main.querySelector('.asset img').naturalWidth"),384);
 await open('Connexion');await open('Accueil');
 assert.equal(await js("main.querySelector('.asset img').src"),thumbnailURL);
 assert.equal(await js("main.querySelectorAll('.asset input[type=range]').length"),0);
 await js("main.querySelector('.asset details:last-child').open=true");
 await until("!!main.querySelector('.asset input[type=range]')");
 await js("(()=>{const slider=main.querySelector('input[type=range]');slider.value=40;slider.dispatchEvent(new Event('input'))})()");
 assert.equal(await js("config.avatar_bounds['welcome-0'][0]"),40);
 await click("Ajouter une scène");assert.equal(await js("main.querySelectorAll('.asset').length"),11);
 const example=Buffer.from(await (await fetch(apiUrl.origin+'/visuals/123/welcome/2')).arrayBuffer()).toString('base64');
 const extraTile="main.querySelector('.asset')";
 await until(extraTile+".querySelector('input[type=file]')!==null");
 await js(`(async()=>{const input=${extraTile}.querySelector('input[type=file]');const dt=new DataTransfer();dt.items.add(new File([Uint8Array.from(atob('${example}'),c=>c.charCodeAt(0))],'essai.png',{type:'image/png'}));input.files=dt.files;await input.onchange()})()`);
 assert.ok(await js(extraTile+".querySelector('img').src.includes('/thumbnails/123/welcome/')"));
 await js(extraTile+".querySelector('img').decode()");
 assert.equal(await js(extraTile+".querySelector('img').naturalWidth"),384);
 await click("Rétablir l’illustration fournie");await until(extraTile+".querySelector('img').src.includes('/previews/')");
 await click("Scènes précédentes");assert.equal(await js("main.querySelectorAll('.asset').length"),20);
 await click("Scènes suivantes");assert.equal(await js("main.querySelectorAll('.asset').length"),11);
 await js("main.querySelector('[role=switch]').click()");
 assert.ok(await js("main.querySelector('.module-body').hidden"));
 await click("Enregistrer les réglages");await open('Accueil');
 assert.ok(await js("config.disabled.includes('welcome') && config.extra_scenes.welcome.length===1"));
 await js("(()=>{const original=config.extra_scenes.welcome;config.extra_scenes.welcome=Array.from({length:200},(_,i)=>1000+i);main.replaceChildren();welcome();config.extra_scenes.welcome=original})()");
 assert.equal(await js("main.querySelectorAll('.asset').length"),20);
 await open('XP et rôles');
 await js("main.querySelectorAll('fieldset')[1].querySelector('input[type=checkbox]').click()");
 assert.equal(await js("config.xp['456']"),10);
 await click("Ajouter un palier");
 await js("(()=>{const s=main.querySelector('.row select');s.value='1234567890123456789';s.dispatchEvent(new Event('change'))})()");
 assert.ok(await js("!!main.querySelector('.row .asset img')"));
 await open('Commandes');await click('Ajouter une commande');
 await js("(()=>{const f=document.activeElement;f.value='carte';f.dispatchEvent(new Event('input'))})()");
 await click('Enregistrer les commandes');assert.equal(await js("config.commands.carte.action"),"profil");
 await open('Commandes');
 const fieldset="Array.from(main.querySelectorAll('fieldset')).find(f=>f.querySelector('legend')?.textContent==='/profil')";
 await js("("+fieldset+").querySelector('details').open=true");
 await until("("+fieldset+").querySelectorAll('select').length>=3");
 await js("(()=>{const f="+fieldset+";const name=f.querySelector('input');name.value='mon-profil';name.dispatchEvent(new Event('input'));const [action,scope,audience]=f.querySelectorAll('select');scope.value='selected';scope.dispatchEvent(new Event('change'));f.querySelector('fieldset input[type=checkbox]').click();audience.value='selected';audience.dispatchEvent(new Event('change'));const uid=[...f.querySelectorAll('label')].find(l=>l.textContent.startsWith('Identifiants des membres')).querySelector('input');uid.value='42';uid.dispatchEvent(new Event('input'))})()");
 await js("[...main.querySelectorAll('fieldset')].find(f=>f.querySelector('legend')?.textContent==='/moi').querySelector('button').click()");
 await click('Enregistrer les commandes');await open('Commandes');
 assert.deepEqual(await js("[config.commands.profil??null,config.commands.moi??null,config.commands['mon-profil'].channels,config.commands['mon-profil'].users]"),[null,null,['456'],['42']]);
 await open('Twitch');assert.equal(await js("main.querySelectorAll('.poster-rule').length"),3);
 await click('Ajouter une affiche');assert.equal(await js("main.querySelectorAll('.poster-rule').length"),4);
 await click('Enregistrer les réglages Twitch');await open('Twitch');assert.equal(await js("config.live_rules.length"),4);
 assert.equal(await js("main.querySelectorAll('article.asset').length"),9);
 await js("main.querySelector('img').loading='eager';main.querySelector('img').decode()");
 for(const width of [1440,1180,390]){
   await call("Emulation.setDeviceMetricsOverride",{width,height:820,deviceScaleFactor:1,mobile:false});
   await open('XP et rôles');
   await js('window.scrollTo(0,document.documentElement.scrollHeight)');
   await until("document.querySelector('.topbar>.module-nav') && document.querySelector('.topbar').getBoundingClientRect().top===0");
   assert.ok(await js("document.querySelector('.scan-screen').getBoundingClientRect().top < 0 && document.querySelector('.scan-screen').clientHeight > innerHeight"), 'Balayage ancré au contenu XP');
   assert.ok(await js("(() => { const screen = document.querySelector('.scan-screen'); const band = getComputedStyle(screen, '::before'); return Math.abs((screen.clientHeight + parseFloat(band.height)) / parseFloat(band.animationDuration) - 140) < 1; })()"), 'Vitesse du balayage sur la page XP');
   assert.equal(await js("document.querySelectorAll('.module-nav a').length"),6);
   assert.ok(await js("document.querySelector('.module-nav').getBoundingClientRect().bottom<innerHeight && document.documentElement.scrollWidth<=innerWidth"));
   await js("window.scrollTo(0,0)");
   await until("document.querySelector('.nav-slot>.module-nav')!==null");
   await js("window.scrollTo(0,document.documentElement.scrollHeight)");
   await until("!!document.querySelector('.topbar>.module-nav')");
   if(width>800) await js("document.querySelector('.topbar .module-nav a[href=\"#twitch\"]').click()");
   else await js("(()=>{const s=document.querySelector('.topbar .module-nav select');s.value='twitch';s.dispatchEvent(new Event('change'))})()");
   await until("main.dataset.page==='Twitch' && window.scrollY===0 && !!document.querySelector('.nav-slot>.module-nav')");
   for(const page of ['Connexion','Image Gen','XP et rôles','Commandes','Modération']){
     await open(page);
     assert.ok(await js("document.documentElement.scrollWidth<=innerWidth && !!main.querySelector('section')"),page+" "+width);
   }
   await open("Twitch");
   assert.ok(await js("document.documentElement.scrollWidth <= innerWidth"),"Largeur Twitch "+width);
   await open("Accueil");
   assert.ok(await js("document.documentElement.scrollWidth <= innerWidth"),"Largeur accueil "+width);
   if(width===390){
     await js("const compact=document.querySelector('.module-nav select');compact.value='xp';compact.dispatchEvent(new Event('change'))");
     await until("main.dataset.page==='XP et rôles' && !main.querySelector('.loading') && !document.querySelector('.projection').getAnimations().length");
   }
   if(width===1180){
     await js("main.querySelector('[role=switch]').click();main.querySelector('img').decode()");
     await js("window.scrollTo(0,0)");
     const png=await call("Page.captureScreenshot",{format:"png"});
     await writeFile(join(tmpdir(),"pandora-discord-accueil-qa.png"),Buffer.from(png.data,"base64"));
   }
 }
 await open('Modération');assert.ok(await js("main.textContent.includes('Modération par mots-clés') && !main.textContent.includes('Administration du serveur')"));
 await js("const toggleFilter=main.querySelector('[role=switch][aria-label*=Modération]');toggleFilter.click()");
 await click('Ajouter une expression');
 await js("const ruleRow=main.querySelector('fieldset');const term=ruleRow.querySelector('input[type=text]');term.value='chat noir';term.dispatchEvent(new Event('input'));ruleRow.querySelector('input[type=checkbox]').click()");
 await click('Enregistrer les réglages');
 await open('Modération');
 assert.equal(await js("config.moderation.rules[0].term"),"chat noir");
 assert.equal(await js("config.moderation.rules[0].response.threshold"),3);
 console.log('Edge : gains, palier, alias, 20 scènes, placement, interrupteurs, affiches Twitch et administration vérifiés.');
 await js("directories.clear();window.listCalls=0;const previousFetch=window.fetch;window.fetch=(url,o)=>{if(['channels','roles'].includes(JSON.parse(o.body).action)){listCalls++;return Promise.resolve(Response.json({error:'Discord 429 · Réessayer dans 60 s'},{status:429}))}return previousFetch(url,o)}");
 await open('Console');
 assert.equal(await js("main.querySelectorAll('.module-tile').length"),6);
 assert.deepEqual(await js("[...main.querySelectorAll('dd')].slice(1).map(e=>e.textContent)"),['—','—']);
 assert.ok(await js("main.querySelector('.sync-message').textContent.includes('429')"));
 for(const name of ['Image Gen','Accueil','Twitch','XP et rôles','Modération','Commandes']){
   await open(name);assert.ok(await js("main.querySelector('section:not(:first-of-type)')!==null || main.textContent.includes('Commandes du serveur')"),name);
 }
 assert.equal(await js("listCalls"),2);
 // The real Pandora card embeds the bot from a different loopback port.
 const parent=createServer((_req,res)=>{res.setHeader('Content-Type','text/html; charset=utf-8');res.end('<iframe title="Administration du bot Discord" style="width:420px;height:700px;border:0" src="'+apiUrl.origin+'/"></iframe>')});
 await new Promise(resolve=>parent.listen(0,'127.0.0.1',resolve));
 try {
   await call('Page.navigate',{url:'http://127.0.0.1:'+parent.address().port+'/'});
   let child;
   for(let i=0;i<40&&!child;i++){const {frameTree}=await call('Page.getFrameTree');child=frameTree.childFrames?.find(f=>f.frame.url.startsWith(apiUrl.origin));if(!child)await delay(40)}
   assert.ok(child,'La carte a chargé la console');
   const {executionContextId}=await call('Page.createIsolatedWorld',{frameId:child.frame.id,worldName:'card-qa'});
   let ready=false;
   for(let i=0;i<30&&!ready;i++){const {result}=await call('Runtime.evaluate',{contextId:executionContextId,expression:"document.querySelectorAll('input[type=password]').length===2 && innerWidth===420 && document.documentElement.scrollWidth<=innerWidth"});ready=result.value;if(!ready)await delay(40)}
   assert.ok(ready,'Connexion utilisable dans la carte étroite');
 } finally {parent.closeAllConnections();await new Promise(resolve=>parent.close(resolve))}
 console.log('Console : données par serveur, six icônes animées, transition et clics rapides, quatre formats, carte embarquée et repli 429 vérifiés.');
 await call('Browser.close').catch(()=>{});
}finally{socket?.close();if(browser.exitCode===null){await Promise.race([new Promise(ok=>browser.once('exit',ok)),delay(2000)]);if(browser.exitCode===null)browser.kill()}await rm(profile,{recursive:true,force:true,maxRetries:5,retryDelay:200}).catch(()=>{});}
