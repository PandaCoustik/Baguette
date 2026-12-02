"use strict";

const consoleModules = [
  {page:"Image Gen", slug:"image-gen", icon:"image", caption:"Atelier d’images", tone:"amber"},
  {page:"XP et rôles", slug:"xp", icon:"xp", caption:"Paliers et progression", tone:"mint"},
  {page:"Accueil", label:"Bienvenue", slug:"bienvenue", icon:"welcome", caption:"Arrivées et anniversaires", tone:"lilac"},
  {page:"Twitch", slug:"twitch", icon:"twitch", caption:"Directs et rediffusions", tone:"lilac"},
  {page:"Commandes", slug:"commandes", icon:"commands", caption:"Actions et raccourcis", tone:"amber"},
  {page:"Modération", slug:"administration", icon:"admin", caption:"Mots-clés et sanctions", tone:"mint"},
];
const homePage = {page:"Console", label:"Centre de commande", slug:"console", tone:"mint"};
const connectionPage = {page:"Connexion", slug:"connexion", icon:"connect", tone:"mint"};
const consolePages = [homePage, ...consoleModules, connectionPage];
const byFragment = () => consolePages.find(page => "#" + page.slug === location.hash);
const svgNS = "http://www.w3.org/2000/svg";
const numberFR = new Intl.NumberFormat("fr-FR");
const budgetFR = new Intl.NumberFormat("fr-FR",{maximumFractionDigits:3});

// Only geometry changes redraw the cut faces. The icons move independently in CSS.
const tileGeometry = new ResizeObserver(entries => {
  for (const {target,contentRect:{width,height}} of entries) {
    const big = target.parentElement?.dataset.icon === "image";
    const dx = big ? 11 : 7, dy = big ? 10 : 7, cut = big ? 23 : 13;
    const r = width-dx-1, b = height-dy-1;
    const leftCut = ["image","welcome","commands"].includes(target.parentElement?.dataset.icon);
    const front = leftCut ? [[1,cut],[cut,1],[r,1],[r,b-cut],[r-cut,b],[1,b]]
      : [[1,1],[r-cut,1],[r,cut],[r,b],[cut,b],[1,b-cut]];
    const back = front.map(([x,y]) => [x+dx,y+dy]);
    const poly = points => "M"+points.map(pair=>pair.join(" ")).join(" L")+" Z";
    const sides = front.flatMap(([x,y],i) => {
      const j = (i+1)%front.length;
      return front[j][1]>y || front[j][0]<x ? [poly([front[i],front[j],back[j],back[i]])] : [];
    });
    const [rear,facets,face,edge] = target.children;
    rear.setAttribute("d",poly(back));
    facets.setAttribute("d",sides.join(" "));
    face.setAttribute("d",poly(front));
    edge.setAttribute("d",leftCut ? "M2 "+cut+" L"+cut+" 2 H"+Math.min(82,r/2)
      : "M2 "+cut+" V2 H"+Math.min(82,r/2));
  }
});

function cutFace(tile) {
  const art = document.createElementNS(svgNS,"svg");
  art.setAttribute("class","tile-hull");
  art.setAttribute("aria-hidden","true");
  for (const part of ["hull-rear","hull-side","hull-front","hull-edge"]) {
    const path = document.createElementNS(svgNS,"path");
    path.setAttribute("class",part);
    art.append(path);
  }
  tile.append(art);
  tileGeometry.observe(art);
}

// The line drawings and individual moving parts are those of the approved console.
const visibleGlyphs = new Set();
let glyphTimer;
function drawGlyph(canvas) {
  const c = canvas.getContext("2d"), name = canvas.dataset.glyph, tint = canvas.dataset.ink;
  const width = canvas.width, height = canvas.height;
  c.setTransform(1,0,0,1,0,0);
  c.clearRect(0,0,width,height);
  c.translate(width/2,height*.46);
  const scale = Math.min(width/75,height/82);
  c.scale(scale,scale);
  const seconds = performance.now()/1000;
  function path(points) {
    c.beginPath();
    c.moveTo(...points[0]);
    for (const point of points.slice(1)) c.lineTo(...point);
  }
  function line(points,weight=1) {
    path(points);
    c.strokeStyle = tint;
    c.lineWidth = weight;
    c.stroke();
    c.lineWidth = 1;
  }
  function polygon(points,fill=tint+"1a") {
    path(points);
    c.closePath();
    c.fillStyle = fill;
    c.fill();
    c.strokeStyle = tint;
    c.stroke();
  }
  if (name === "image") {
    const sheet = [[-34,-15],[26,-26],[33,11],[-27,23]];
    const wave = Math.sin(seconds/1.5);
    c.translate(0,wave*4);
    for (const offset of [14+wave*4,7+wave*2]) polygon(sheet.map(([x,y])=>[x,y+offset]));
    polygon(sheet,"#312e2b");
    polygon([[-25,13],[-12,-6],[-5,0],[5,-12],[24,4]],tint+"38");
    c.beginPath();
    c.arc(13,-15,3.8,0,2*Math.PI);
    c.fillStyle = tint;
    c.fill();
  } else if (name === "xp") {
    for (let i=0;i<3;i++) {
      const x=i*17-24, y=-i*8-3*(1+Math.sin(seconds*1.55-i*.9));
      polygon([[x,11],[x,y],[x+11,y-5],[x+11,6]]);
      line([[x,y],[x+11,y-5]],2);
    }
  } else if (name === "welcome") {
    polygon([[-23,16],[-23,-15],[5,-23],[5,10]]);
    const edge = -7+8*Math.sin(seconds*1.1);
    polygon([[-20,16],[-20,-12],[edge,-6],[edge,22]]);
    line([[0,3],[26,3],[19,-3]],2);
  } else if (name === "twitch") {
    polygon([[-26,-14],[18,-20],[27,-12],[27,10],[0,15],[-12,24],[-12,16],[-26,17]]);
    const wave = Math.sin(seconds*1.4);
    c.translate(2*wave,0);
    c.scale(1+.13*wave,1+.13*wave);
    polygon([[-7,-9],[9,-3],[-7,7]]);
  } else if (name === "commands") {
    polygon([[-29,-11],[24,-18],[29,12],[-25,19]]);
    line([[-17,-4],[-9,1],[-17,7]],2);
    c.globalAlpha = .64+.36*Math.sin(seconds*2.7);
    line([[-3,7],[11,5]],3);
    c.globalAlpha = 1;
  } else if (name === "admin") {
    for (let i=0;i<3;i++) {
      const y=i*12-11, x=[-11,12,-3][i]+6*Math.sin(seconds*.98+i*1.9);
      line([[-26,y+4],[26,y-4]]);
      polygon([[x-4,y-3],[x+4,y-5],[x+4,y+2],[x-4,y+4]]);
    }
  }
}
function scheduleGlyphs() {
  clearInterval(glyphTimer);
  if (document.hidden || !visibleGlyphs.size) return;
  glyphTimer = setInterval(() => visibleGlyphs.forEach(drawGlyph),65);
}
const glyphVisibility = new IntersectionObserver(entries => {
  for (const entry of entries) {
    if (entry.isIntersecting && entry.target.isConnected) visibleGlyphs.add(entry.target);
    else visibleGlyphs.delete(entry.target);
  }
  scheduleGlyphs();
});
const glyphSize = new ResizeObserver(entries => {
  for (const {target,contentRect} of entries) {
    const density = Math.min(devicePixelRatio,2);
    target.width = Math.max(1,Math.round(contentRect.width*density));
    target.height = Math.max(1,Math.round(contentRect.height*density));
    drawGlyph(target);
  }
});
document.addEventListener("visibilitychange",scheduleGlyphs);
function projectedGlyph(parent,name) {
  const canvas = el("canvas",null,parent);
  canvas.className = "orb-icon icon-"+name;
  canvas.setAttribute("aria-hidden","true");
  canvas.dataset.glyph = name;
  canvas.dataset.ink = getComputedStyle(parent).getPropertyValue("--accent").trim();
  glyphSize.observe(canvas);
  glyphVisibility.observe(canvas);
}

function orbitalIcon(parent, name) {
  const svg = document.createElementNS(svgNS,"svg");
  svg.setAttribute("aria-hidden","true");
  svg.setAttribute("viewBox",name === "image" ? "0 0 96 80" : "0 0 64 56");
  svg.setAttribute("class","orb-icon icon-" + name);
  const ink = document.createElementNS(svgNS,"g");
  ink.setAttribute("class","orb-ink");
  const symbol = document.createElementNS(svgNS,"use");
  symbol.setAttribute("href","#orb-" + name);
  ink.append(symbol);
  svg.append(ink);
  parent.append(svg);
}

function placeNavigation(docked) {
  if (!document.body.dataset.view) return;
  const nav = $(".module-nav"), slot = $(".nav-slot"), header = $(".topbar");
  const home = document.body.dataset.view === "console";
  if (docked !== (nav.parentElement === header)) {
    slot.style.height = docked && !home ? slot.offsetHeight + "px" : "";
    const focused = nav.contains(document.activeElement) && document.activeElement;
    const parent = docked ? header : slot;
    const before = docked ? $(".server") : null;
    if (parent.moveBefore) parent.moveBefore(nav,before);
    else parent.insertBefore(nav,before);
    if (focused && document.activeElement !== focused) focused.focus({preventScroll:true});
  }
  nav.hidden = home && !docked;
}

function observeProjection(frame){
  const outline = (name, d) => frame.querySelector("." + name).setAttribute("d",d);
  // A single vector surface spans the whole console, even very long settings pages.
  const observer=new ResizeObserver(([entry]) => {
    const width = Math.round(entry.contentRect.width), height = Math.round(entry.contentRect.height);
    const w = width - 7, h = height - 29, mid = Math.round(w / 2);
    const k = Math.min(34, Math.floor(width * .05)), notch = Math.round(w * .69);
    const edge = (x,y) => [
      "M",x+1,y+k+1,"L",x+k+1,y+1,"H",x+notch,"l",12,7,"H",x+w-k,
      "L",x+w,y+k,"V",y+h-k,"l",-k,k,"H",x+k,"L",x+1,y+h-k,"Z",
    ].join(" ");
    outline("rear",edge(5,5));
    outline("face",edge(0,0));
    outline("mesh",edge(0,0));
    outline("rim","M "+(k+5)+" 6 H "+notch+" M 6 "+(k+4)+" V "+(h-k-2)+" M "+(w-6)+" "+(k+4)+" V "+(h-k-2));
    outline("beam","M "+k+" "+h+" H "+(w-k)+" L "+(mid+35)+" "+(height-9)+" H "+(mid-35)+" Z");
    outline("emitter","M "+(mid-43)+" "+(height-8)+" l 8 -5 h 77 v 5 l -9 5 h -76 z");
    outline("emitter-lights","M "+(mid-17)+" "+(height-8)+" h 34");
  });
  observer.observe(frame);
  return observer;
}

function initializeConsole() {
  const nav = $(".module-nav");
  for (const page of consoleModules) {
    const a = el("a",null,nav);
    a.href = "#" + page.slug;
    a.dataset.tone = page.tone;
    if (page.icon) projectedGlyph(a,page.icon);
    el("span",page.label || page.page,a);
  }
  const selectNav = el("select",null,nav);
  selectNav.setAttribute("aria-label","Ouvrir un module");
  for (const page of consolePages) option(selectNav, page.slug, page.label || page.page);
  selectNav.onchange = () => navigateConsole(consolePages.find(page => page.slug === selectNav.value),selectNav);
  const header = $(".topbar"), trigger = $(".nav-trigger");
  let crossing;
  new ResizeObserver(() => {
    crossing?.disconnect();
    const height = header.offsetHeight;
    crossing = new IntersectionObserver(([entry]) => {
      placeNavigation(window.scrollY > 0 && entry.boundingClientRect.bottom <= height);
    }, {rootMargin:"-"+height+"px 0px 0px 0px"});
    crossing.observe(trigger);
  }).observe(header);
  observeProjection($(".projection-frame"));
  $(".skip").onclick = e => { e.preventDefault(); main.focus(); };
  document.addEventListener("click",event => {
    if (event.defaultPrevented || event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const link = event.target.closest('a[href^="#"]');
    const page = link && consolePages.find(p => link.hash === "#" + p.slug);
    if (!page) return;
    event.preventDefault();
    navigateConsole(page,link);
  });
  window.addEventListener("hashchange",() => {
    navigateConsole(byFragment() || homePage,null,false);
  });
}

let projectionMotion;
function expandProjection(origin) {
  const panel = $(".projection");
  const box = panel.getBoundingClientRect();
  const visibleHeight = Math.min(box.height,innerHeight-box.top);
  if (!panel.animate || !origin.width || !origin.height || box.width<=0 || visibleHeight<=0) return;
  const transform = "translate("+(origin.left-box.left)+"px,"+(origin.top-box.top)+"px) scale("+
    (origin.width/box.width)+","+(origin.height/visibleHeight)+")";
  // Scale the actual controls. Long forms show their first screen during the zoom.
  const crop = "inset(0 0 "+Math.max(0,box.height-visibleHeight)+"px 0)";
  const motion = panel.animate([
    {transform,clipPath:crop}, {transform:"none",clipPath:crop}
  ],{duration:290,easing:"cubic-bezier(.22,.72,.2,1)"});
  projectionMotion = motion;
  motion.onfinish = () => { if (projectionMotion===motion) projectionMotion=null; };
}

function navigateConsole(page,source,updateUrl=true) {
  if (!page || page.page===tab) return;
  if (updateUrl && location.hash !== "#" + page.slug) history.pushState(null,"","#"+page.slug);
  tab = page.page;
  const origin = source?.getBoundingClientRect();
  source?.setAttribute("aria-busy","true");
  render(origin,true).catch(e => note(e.message)).finally(()=>source?.removeAttribute("aria-busy"));
}

let stopMascot;
function animateMascot(lane) {
  const sprite=el("span",null,lane);
  let timer, motion, visible=false, fraction=Math.random();
  const range=()=>Math.max(0,lane.clientWidth-sprite.offsetWidth);
  const pose=(x,y=0)=>`translate(${x}px,${y}px)`;
  function schedule() {
    clearTimeout(timer);
    if (visible && !document.hidden && range()>8)
      timer=setTimeout(hop,1000+Math.random()*5000);
  }
  function reset() {
    if (motion) {
      motion.onfinish=null;
      motion.cancel();
      motion=null;
    }
    sprite.style.transform=pose(fraction*range());
    schedule();
  }
  function hop() {
    const width=range();
    if (!visible || document.hidden || width<=8) return;
    const from=fraction*width;
    const right=from<width*.2 || (from<width*.8 && Math.random()<.5);
    const space=right?width-from:from;
    const distance=Math.min(space,30+Math.random()*210);
    const to=from+(right?distance:-distance);
    const jumps=Math.max(1,Math.ceil(distance/46));
    // How Many Panda: abs(sin(t * 15)) with a peak at 18% of the sprite height.
    const frames=Array.from({length:jumps*8+1},(_,i)=>{
      const progress=i/(jumps*8);
      return {transform:pose(from+(to-from)*progress,-Math.abs(Math.sin(progress*jumps*Math.PI))*sprite.offsetHeight*.18)};
    });
    fraction=to/width;
    sprite.style.transform=pose(to);
    motion=sprite.animate(frames,{duration:jumps*Math.PI/15*1000,easing:"linear"});
    motion.onfinish=()=>{motion=null;schedule()};
  }
  const resize=new ResizeObserver(reset);
  const sight=new IntersectionObserver(([entry])=>{visible=entry.isIntersecting;reset()});
  resize.observe(lane);sight.observe(lane);
  document.addEventListener("visibilitychange",reset);
  return ()=>{
    visible=false;clearTimeout(timer);
    resize.disconnect();sight.disconnect();
    document.removeEventListener("visibilitychange",reset);
    if(motion){motion.onfinish=null;motion.cancel()}
  };
}

function setConsolePage(page) {
  tileGeometry.disconnect();
  glyphVisibility.disconnect();
  glyphSize.disconnect();
  visibleGlyphs.clear();
  scheduleGlyphs();
  document.body.dataset.view = page.slug;
  document.body.dataset.tone = page.tone;
  document.title = (page.label || page.page) + " · Baguette";
  const nav = $(".module-nav");
  placeNavigation(false);
  for (const glyph of nav.querySelectorAll("canvas")) {
    glyphSize.observe(glyph);
    glyphVisibility.observe(glyph);
  }
  nav.querySelector("select").value = page.slug;
  for (const a of document.querySelectorAll(".module-nav a, #connection, .brand")) {
    if (a.hash === "#" + page.slug) a.setAttribute("aria-current","page");
    else a.removeAttribute("aria-current");
  }
  const head = el("div",null,main);
  head.className = "page-head";
  const isHome = page === homePage;
  const intro = isHome ? el("div",null,head) : head;
  if (isHome) intro.className = "overview-heading";
  const kicker = el("div",null,intro);
  kicker.className = "kicker";
  el("span",isHome ? "Baguette / Vue d’ensemble" : "Baguette / Réglages",kicker);
  if (isHome) {
    const options = el("a",null,intro);
    options.className = "overview-options";
    options.href = "#" + connectionPage.slug;
    options.setAttribute("aria-label","Options de connexion");
    orbitalIcon(options,"gear");
    el("span","Options",options);
  }
  stopMascot?.();
  const row=el("div",null,head);
  row.className="heading-row";
  el("h1",page.label || page.page,row);
  const lane=el("div",null,row);
  lane.className="mascot-lane";
  lane.setAttribute("aria-hidden","true");
  stopMascot=animateMascot(lane);
  if (page === connectionPage) orbitalIcon(head,page.icon);
  else if (page.icon) projectedGlyph(head,page.icon);
}

function displayGateway(state) {
  const known = typeof state.discord === "boolean";
  const online = state.discord && /^Connecté(?:$|\s|·)/u.test(state.gateway || "");
  const lost = /^Déconnecté/u.test(state.gateway || "");
  const status = !known ? "État indisponible" : !state.discord ? "À connecter" : online ? "En ligne" : lost ? "Déconnecté" : "Connexion en cours";
  document.body.dataset.link = online ? "online" : "waiting";
  $("#state").textContent = status;
  const connection = $("#connection");
  connection.title = state.gateway || status;
  connection.setAttribute("aria-label","Connexion du bot · " + status);
  const label = main.querySelector("[data-gateway]");
  if (label) {
    label.textContent = status;
    main.querySelector("[data-gateway-detail]").textContent = online
      ? "Compte Discord · " + (state.gateway.split(" · ")[1] || "Bot")
      : state.gateway || (!known ? "Le bot local ne répond pas." : state.discord ? "Connexion à Discord en cours." : "Configure l’accès Discord dans Connexion.");
  }
}

function botIdentity(band,state,server=null){
  const scoped=!!server;
  const target=server?{guild:server.id}:{};
  const title=server?"Identité sur "+server.name:"Profil global Discord";
  const read=()=>api(scoped?"guild_identity":"bot_identity",target);
  const cell=el("div",null,band);
  cell.className="identity-cell";
  el("span",title,cell).className="eyebrow";
  const line=el("div",null,cell);
  line.className="identity-line";
  const portrait=el("img",null,line);
  portrait.alt="";portrait.hidden=true;
  const name=el("b",state.discord?"Chargement…":"Bot à connecter",line);
  let current;
  function show(user){
    current=user;name.textContent=user.nick || user.username;
    portrait.src=user.guild_avatar ? "https://cdn.discordapp.com/guilds/"+server.id+"/users/"+user.id+"/avatars/"+user.guild_avatar+".png?size=128" : user.avatar
      ? "https://cdn.discordapp.com/avatars/"+user.id+"/"+user.avatar+".png?size=128"
      : "https://cdn.discordapp.com/embed/avatars/"+Number((BigInt(user.id)>>22n)%6n)+".png";
    portrait.hidden=false;
  }
  if(!state.discord)return;
  read().then(show).catch(()=>{name.textContent="Profil indisponible"});
  const edit=button(line,null,async()=>{
    if(!current)show(await read());
    const {dialog,frame}=projectionDialog(cell,"Modifier le profil Discord",edit);
    const head=el("header",null,frame);
    el("h2",title,head);
    el("p",scoped?"Ces réglages s’appliquent uniquement à ce serveur.":"Ce profil s’applique aux serveurs qui utilisent le profil par défaut.",head);
    const fields=el("div",null,frame);
    fields.className="identity-fields";
    const preview=el("img",null,fields);
    preview.alt="Aperçu de l’avatar Discord";preview.src=portrait.src;
    const controls=el("div",null,fields);
    const original=current.nick || current.username;
    const field=input(controls,scoped?"Surnom sur ce serveur":"Nom sur Discord","text",original);
    field.maxLength=32;
    const file=input(controls,"Importer une image","file","");
    file.accept="image/png,image/jpeg,image/webp";
    file.onchange=()=>{
      if(file.files[0]){
        const reader=new FileReader(),chosen=file.files[0];
        reader.onload=()=>{if(chosen===file.files[0])preview.src=reader.result};
        reader.readAsDataURL(chosen);
      }else preview.src=portrait.src;
    };
    const reset=scoped?input(frame,"Utiliser le profil par défaut","checkbox",!current.nick && !current.guild_avatar):null;
    function updateMode(){
      const inherit=!!reset?.checked;
      field.disabled=file.disabled=inherit;
      if(inherit){
        field.value=current.username;file.value="";
        preview.src=current.avatar?"https://cdn.discordapp.com/avatars/"+current.id+"/"+current.avatar+".png?size=128":"https://cdn.discordapp.com/embed/avatars/"+Number((BigInt(current.id)>>22n)%6n)+".png";
      }else{field.value=original;preview.src=portrait.src}
    }
    if(reset){reset.oninput=updateMode;updateMode()}
    const actions=el("footer",null,frame);
    button(actions,"Annuler",()=>dialog.close());
    button(actions,"Enregistrer",async()=>{
      const args={};
      if(reset?.checked){if(current.nick || current.guild_avatar)args.reset=true}
      else if(field.value.trim()!==original)args.username=field.value.trim();
      if(file.files[0])args.avatar=await prepareVisual(file.files[0],{group:"rank",i:8,size:[512,512]});
      if(Object.keys(args).length)show(await api(scoped?"set_guild_identity":"set_bot_identity",{...target,...args}));
      dialog.close();
    },true);
    dialog.showModal();
  });
  edit.className="identity-pencil";
  edit.title="Modifier le profil Discord";
  edit.setAttribute("aria-label",edit.title);
  const icon=document.createElementNS(svgNS,"svg");
  icon.setAttribute("viewBox","0 0 24 24");
  icon.setAttribute("aria-hidden","true");
  const path=document.createElementNS(svgNS,"path");
  path.setAttribute("d","M15 5l4 4M4 20l4.8-1.1L20 7.7a1.6 1.6 0 000-2.3l-1.4-1.4a1.6 1.6 0 00-2.3 0L5.1 15.2 4 20Z");
  icon.append(path);edit.append(icon);
}
function projectionDialog(parent,label,trigger){
  const dialog=el("dialog",null,parent);
  dialog.className="identity-editor";
  dialog.setAttribute("aria-label",label);
  const frame=el("div",null,dialog);
  frame.className="identity-frame";
  const hull=document.querySelector(".projection>.projection-frame").cloneNode(true);
  hull.querySelector("defs")?.remove();
  frame.append(hull);
  const observer=observeProjection(hull);
  const scan=el("div",null,frame);
  scan.className="scan-clip";
  el("div",null,scan).className="scan-screen";
  dialog.onclose=()=>{observer.disconnect();dialog.remove();trigger.focus()};
  return {dialog,frame};
}
function overviewStructure(state, serverInfo) {
  const band = el("div",null,main);
  band.className = "overview-band";
  const bot = el("div",null,band);
  bot.className = "status-cell";
  const caption = el("span","État du bot",bot);
  caption.className = "eyebrow";
  caption.prepend(Object.assign(document.createElement("i"),{className:"lamp"}));
  el("strong",null,bot).dataset.gateway = "";
  el("small",null,bot).dataset.gatewayDetail = "";
  displayGateway(state);
  if(serverInfo)botIdentity(band,state,serverInfo);
  const info = el("div",null,band);
  info.className = "server-cell";
  const id = el("div",null,info);
  el("span","Serveur sélectionné",id).className = "eyebrow";
  el("strong",serverInfo?.name || (loadingGuilds ? "Recherche des serveurs…" : "Aucun serveur sélectionné"),id);
  const stats = el("dl",null,info);
  stats.className = "server-stats";
  function metric(label,value) {
    const pair = el("div",null,stats);
    el("dt",label,pair);
    return el("dd",value,pair);
  }
  const members = serverInfo?.approximate_member_count;
  const memberLabel = metric("Membres",Number.isFinite(members) ? "≈ " + numberFR.format(members) : "—");
  memberLabel.title = "Effectif approximatif communiqué par Discord";
  const roomCount = metric("Salons","—"), roleCount = metric("Rôles","—");
  const heading = el("div",null,main);
  heading.className = "modules-heading";
  el("h2","Accès aux modules",heading);
  button(heading,"Actualiser",bootstrap).className = "refresh";
  const grid = el("div",null,main);
  grid.className = "module-grid";
  const tiles = new Map();
  for (const module of consoleModules) {
    const a = el("a",null,grid);
    a.className = "module-tile";
    a.href = "#" + module.slug;
    a.dataset.tone = module.tone;
    a.dataset.icon = module.icon;
    cutFace(a);
    const face = el("span",null,a);
    face.className = "tile-face";
    projectedGlyph(face,module.icon);
    const copy = el("span",null,face);
    copy.className = "tile-copy";
    el("strong",module.label || module.page,copy);
    el("small",module.caption,copy);
    const arrow = el("span","↗",face);
    arrow.className = "tile-arrow";
    arrow.setAttribute("aria-hidden","true");
    tiles.set(module.icon,face);
  }
  const budget = el("span",null,tiles.get("image"));
  budget.className = "tile-budget";
  el("span","Budget utilisé",budget);
  const amount = el("b","—",budget);
  const gauge = el("meter",null,budget);
  gauge.hidden = true;
  gauge.setAttribute("aria-label","Budget Image Gen utilisé");
  const ladder = el("span",null,tiles.get("xp"));
  ladder.className = "ladder";
  return {roomCount,roleCount,amount,gauge,ladder};
}

function overviewData(server) {
  return [api("overview",{guild:server}),directory("channels",server),directory("roles",server)];
}
async function renderOverview(version,state,serverInfo,requests) {
  const view = overviewStructure(state,serverInfo);
  if (!guild) {
    if (loadingGuilds) return;
    const b = el("div",null,main);
    b.className = "sync-message";
    el("span",state.discord === false ? "Connecte le bot pour ouvrir les réglages de ton serveur." : "Les données s’afficheront dès qu’un serveur sera disponible.",b);
    el("a","Ouvrir la connexion",b).href = "#connexion";
    return;
  }
  const server = guild;
  const [totals,rooms,ranksRequest] = requests || overviewData(server);
  let summary, groups;
  const issues = [];
  function ranks() {
    if (!summary || !groups) return;
    view.ladder.replaceChildren();
    const names = new Map(groups.rows.map(r => [r.id,r.name]));
    const ordered = [...summary.ranks].sort((a,b) => a.xp - b.xp);
    for (const rank of ordered.slice(0,4)) {
      const tag = el("span",names.get(rank.role) || numberFR.format(rank.xp) + " XP",view.ladder);
      tag.title = numberFR.format(rank.xp) + " XP";
    }
    if (ordered.length > 4) el("span","+" + (ordered.length-4),view.ladder);
  }
  await Promise.all([
    totals.then(result => {
      if (version !== revision) return;
      summary = result;
      view.amount.textContent = budgetFR.format(result.spent) + " / " + budgetFR.format(result.budget) + " $";
      if (result.reserved > 0) el("small",usd(result.reserved) + " réservés",view.amount);
      if (result.budget > 0) {
        view.gauge.max = result.budget;
        view.gauge.value = result.spent;
        view.gauge.hidden = false;
      }
      ranks();
    }).catch(error => issues.push(error.message)),
    rooms.then(entry => {
      if (version !== revision) return;
      if (entry.known) view.roomCount.textContent = numberFR.format(entry.rows.filter(c => c.type !== 4).length);
      if (entry.warning) issues.push(entry.warning);
    }),
    ranksRequest.then(entry => {
      if (version !== revision) return;
      groups = entry;
      if (entry.known) view.roleCount.textContent = numberFR.format(entry.rows.filter(r => r.id !== server).length);
      if (entry.warning) issues.push(entry.warning);
      ranks();
    }),
  ]);
  if (version === revision && issues.length) {
    el("p","Certaines données attendent une actualisation. " + [...new Set(issues)].join(" · "),main).className = "sync-message";
  }
}
