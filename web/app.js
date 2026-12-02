"use strict";
const $ = (s) => document.querySelector(s),
  main = $("main"),
  picker = $("#guild");
let catalog=[];
let tab = (byFragment() || homePage).page,
  guild = "",
  guilds = [],
  connectionState = {},
  loadingGuilds = false,
  config,
  channels = [],
  roles = [],
  revision = 0;
const usd = new Intl.NumberFormat("fr-FR", {
    style: "currency",
    currency: "USD",
    maximumFractionDigits: 3,
  }).format;
function el(tag, text, parent) {
  const e = document.createElement(tag);
  if (text != null) e.textContent = text;
  if (parent) parent.append(e);
  return e;
}
let noticeTimer;
function note(t) {
  const notice = $("#notice");
  clearTimeout(noticeTimer);
  notice.textContent = t;
  if (t) {
    noticeTimer = setTimeout(() => { notice.textContent = ""; }, 5000);
  }
}
function section(title) {
  const b = el("section", null, main);
  el("h2", title, b);
  return b;
}
function button(p, label, fn, primary = false) {
  const b = el("button", label, p);
  if (primary) b.className = "primary";
  b.onclick = async () => {
    b.disabled = true;
    try {
      await fn();
    } catch (e) {
      note(e.message);
    } finally {
      b.disabled = false;
    }
  };
  return b;
}
function input(p, label, type, value, change) {
  const l = el("label", label, p),
    i = el("input", null, l);
  i.type = type;
  if (type === "checkbox") i.checked = value;
  else i.value = value ?? "";
  i.oninput = () =>
    change?.(
      type === "checkbox"
        ? i.checked
        : type === "number"
          ? Number(i.value)
          : i.value,
    );
  return i;
}
function option(s, id, name) {
  const o = el("option", name, s);
  o.value = id;
  return o;
}
function select(p, label, items, value, change, multi = false) {
  const l = el("label", label, p),
    s = el("select", null, l);
  s.multiple = multi;
  if (!multi) option(s, "", "Désactivé");
  for (const item of items) {
    const o = option(s, item.id, item.name);
    o.selected = multi ? value.includes(item.id) : value === item.id;
  }
  s.onchange = () =>
    change(multi ? [...s.selectedOptions].map((x) => x.value) : s.value);
  return s;
}
async function api(action, args = {}) {
  const r = await fetch("/api", {
    method: "POST",
    headers: { "content-type": "application/json", "x-pandora-admin": "local" },
    body: JSON.stringify({ action, guild, ...args }),
  });
  const data = await r.json();
  if (!r.ok) throw Error(data.error || "Action refusée");
  return data;
}
function link(p, text, url) {
  const a = el("a", text, p);
  a.href = url;
  a.target = "_blank";
  a.rel = "noopener noreferrer";
  return a;
}
async function bootstrap() {
  const run = ++bootstrapGeneration;
  let warning = "";
  let receivedStatus = false;
  try {
    const state = await api("status");
    if (run !== bootstrapGeneration) return;
    receivedStatus = true;
    updateConnection(state);
    if (!byFragment()) tab = state.discord ? homePage.page : connectionPage.page;
    if (!state.discord) {
      guilds = [];
    } else {
      loadingGuilds = true;
      if (!main.dataset.page && tab === homePage.page) render().catch(e=>note(e.message));
      const servers = await api("guilds");
      if (run !== bootstrapGeneration) return;
      guilds = servers;
    }
  } catch (error) {
    warning = error.message;
    if (!receivedStatus && run === bootstrapGeneration) updateConnection({});
  }
  if (run !== bootstrapGeneration) return;
  loadingGuilds = false;
  picker.replaceChildren();
  for (const server of guilds) option(picker, server.id, server.name);
  guild = guilds.some(server => server.id === guild) ? guild : picker.value;
  picker.value = guild;
  picker.hidden = !picker.length;
  await render();
  if (warning && run === bootstrapGeneration) note(warning);
}
let bootstrapGeneration = 0;
let lastConnectionUpdate = Date.now(), gatewayTimer;
function updateConnection(state) {
  lastConnectionUpdate = Date.now();
  connectionState = state;
  displayGateway(state);
}
function watchConnection() {
  clearTimeout(gatewayTimer);
  if (document.hidden) return;
  gatewayTimer = setTimeout(async () => {
    const run = bootstrapGeneration;
    const state = await api("status").catch(() => ({}));
    if (run === bootstrapGeneration) updateConnection(state);
    watchConnection();
  }, Math.max(1000, 60000 - (Date.now() - lastConnectionUpdate)));
}
document.addEventListener("visibilitychange",watchConnection);
watchConnection();
picker.onchange = () => {
  guild = picker.value;
  render().catch((e) => note(e.message));
};
initializeConsole();
const directories = new Map();
async function directory(action, server) {
  const key = server + "/" + action;
  let entry = directories.get(key);
  if (!entry) {
    entry = {rows: [], known: false, until: 0, warning: "", pending: null};
    directories.set(key, entry);
  }
  if (entry.until > Date.now()) return entry;
  if (!entry.pending) {
    entry.pending = api(action, {guild: server}).then(rows => {
      entry.rows = rows;
      entry.known = true;
      entry.warning = "";
      entry.until = Date.now() + 120000;
    }).catch(error => {
      const retry = error.message.match(/dans (\d+) s/);
      entry.warning = error.message;
      entry.until = Date.now() + (retry ? Number(retry[1]) : 15) * 1000;
    }).finally(() => { entry.pending = null; });
  }
  await entry.pending;
  return entry;
}
function editorData(page,server) {
  const needsRoles = ["Image Gen","XP et rôles","Twitch","Commandes"].includes(page);
  const needsArt = ["Accueil","XP et rôles","Twitch"].includes(page);
  return Promise.all([
    api("config",{guild:server}),
    directory("channels",server),
    needsRoles ? directory("roles",server) : null,
    needsArt ? api("visual_catalog",{guild:server}) : [],
    page === "Image Gen" ? api("image_dashboard",{guild:server}) :
      page === "Twitch" ? api("twitch_status",{guild:server}) :
      null,
  ]);
}
async function render(origin,focusHeading=false) {
  const version = ++revision;
  projectionMotion?.cancel();
  await buildPage(version,origin,focusHeading);
  if (origin && version===revision) expandProjection(origin);
}
async function buildPage(version,origin,focusHeading) {
  const editor = guild && tab !== homePage.page && tab !== connectionPage.page;
  // Keep the previous page interactive until the destination data is available.
  const pending = editor ? editorData(tab,guild).then(data => ({data}),error => ({error})) : null;
  const overview = guild && origin && tab===homePage.page ? overviewData(guild) : null;
  if (overview) await Promise.allSettled(overview);
  if (origin && pending) await pending;
  if (version !== revision) return;
  note("");
  main.replaceChildren();
  window.scrollTo(0,0);
  main.dataset.page=tab;
  setConsolePage(consolePages.find(page => page.page === tab) || homePage);
  if (focusHeading) {
    const title = main.querySelector("h1");
    title.tabIndex = -1;
    title.focus({preventScroll:true});
  }
  if (tab === homePage.page) {
    await renderOverview(version,connectionState,guilds.find(server => server.id === guild),overview);
    return;
  }
  if (tab === "Connexion") {
    const b = section("Accès du bot");
    if(connectionState.discord)botIdentity(b,connectionState);
    const token = input(b, "Token Discord", "password", "");
    const key = input(b, "Clé OpenAI pour les images", "password", "");
    token.autocomplete = key.autocomplete = "new-password";
    button(
      b,
      "Tester Discord et enregistrer",
      async () => {
        await api("credentials", { discord: token.value, image: key.value });
        token.value = key.value = "";
        await bootstrap();
        note("Accès enregistrés.");
      },
      true,
    );
    button(b, "Obtenir le lien d’installation", async () =>
      link(b, "Installer sur Discord", await api("invite")),
    );
  button(b, "Actualiser la connexion", bootstrap);
    button(b, "Redémarrer le bot Discord", async () => {
      if (!window.confirm("Redémarrer maintenant le bot Discord et recharger ses réglages ?")) return;
      const { instance } = await api("restart");
      note("Redémarrage demandé…");
      await waitForRestart(instance);
    });
    el(
      "p",
      "Active Server Members Intent dans le portail Discord pour recevoir les arrivées.",
      b,
    );
    maintenanceSettings();
    return;
  }
  if (!guild) {
    el(
      "p",
      "Connecte le bot et installe-le sur un serveur pour ouvrir ce module.",
      main,
    );
    el("a","Ouvrir la connexion",main).href = "#connexion";
    return;
  }
  const loading = el("p","Chargement des réglages…",main);
  loading.className = "loading";
  try {
    const result = await pending;
    if (version !== revision) return;
    if (result.error) throw result.error;
    const [settings, rooms, groups, items, extra] = result.data;
    loading.remove();
    config = settings; channels = rooms?.rows || []; roles = groups?.rows || []; catalog = items;
    const missing = [[rooms,"salons"],[groups,"rôles"]].filter(([entry])=>entry?.warning);
    if (missing.length) {
      const panel = section("Synchronisation Discord");
      el("p", "Actualisation en attente pour les " + missing.map(([,name])=>name).join(" et les ") + ". " + missing[0][0].warning, panel);
      button(panel,"Réessayer la synchronisation",render);
    }
    if (tab === "Image Gen") {
      imageSettings(); dashboard(extra);
    } else if (tab === "Accueil") {
      welcome();
      welcomeTest(version);
    } else if (tab === "Twitch") twitchSettings(extra);
    else if (tab === "Commandes") commandSettings();
    else if (tab === "Modération") moderationSettings();
    else xp();
  } catch (error) {
    if (version !== revision) return;
    loading.remove();
    const panel = section("Réglages indisponibles");
    el("p",error.message,panel);
    button(panel,"Réessayer",render);
  }
}
async function waitForRestart(instance,expectedVersion){
  for(let i=0;i<60;i++){
    await new Promise(resolve=>setTimeout(resolve,1000));
    const current=await api("status").catch(()=>null);
    if(current?.instance&&current.instance!==instance){
      if(expectedVersion&&current.version!==expectedVersion.replace(/^v/,"")){
        throw Error("La mise à jour n’a pas démarré. Baguette utilise la version précédente.");
      }
      window.location.reload();
      return;
    }
  }
  throw Error("Redémarrage demandé, retour du bot non confirmé.");
}

function maintenanceSettings(){
  const backups=section("Sauvegarde locale");
  el("p","La sauvegarde chiffrée inclut les clés, les réglages, les images importées et les données de tous les serveurs.",backups);
  const password=input(backups,"Mot de passe de sauvegarde (12 caractères minimum)","password","");
  password.autocomplete="new-password";
  const repeat=input(backups,"Confirmer le mot de passe","password","");
  repeat.autocomplete="new-password";
  button(backups,"Télécharger la sauvegarde",async()=>{
    if(password.value.length<12||password.value!==repeat.value)throw Error("Saisis deux fois le même mot de passe d’au moins 12 caractères.");
    const response=await fetch("/backup",{method:"POST",headers:{"content-type":"application/json","x-pandora-admin":"local"},body:JSON.stringify({password:password.value})});
    if(!response.ok)throw Error((await response.json().catch(()=>null))?.error||"La sauvegarde a échoué.");
    const url=URL.createObjectURL(await response.blob());
    const download=el("a",null,backups);
    download.href=url;
    download.download="Baguette-"+new Date().toISOString().slice(0,10)+".baguette";
    download.click();
    download.remove();
    setTimeout(()=>URL.revokeObjectURL(url),30_000);
    password.value=repeat.value="";
    note("Sauvegarde chiffrée prête.");
  });
  const file=input(backups,"Fichier de sauvegarde","file","");
  file.accept=".baguette";
  const restorePassword=input(backups,"Mot de passe du fichier","password","");
  restorePassword.autocomplete="current-password";
  button(backups,"Restaurer la sauvegarde…",async()=>{
    const selected=file.files[0];
    if(!selected||!restorePassword.value)throw Error("Choisis un fichier et saisis son mot de passe.");
    if(selected.size>512*1024*1024)throw Error("La sauvegarde dépasse 512 Mio.");
    if(!window.confirm("Remplacer toutes les données locales de Baguette et redémarrer ? Une sauvegarde de l’état actuel sera créée."))return;
    const encoded=btoa(String.fromCharCode(...new TextEncoder().encode(restorePassword.value)));
    const response=await fetch("/restore",{method:"POST",headers:{"content-type":"application/octet-stream","x-pandora-admin":"local","x-baguette-backup-password":encoded},body:selected});
    const status=await response.json().catch(()=>null);
    if(!response.ok)throw Error(status?.error||"La restauration a échoué.");
    restorePassword.value="";
    note("Restauration en cours. Copie précédente : "+status.recovery);
    await waitForRestart(status.instance);
  });

  const updates=section("Mises à jour");
  const state=el("p","Recherche de la version installée…",updates);
  state.setAttribute("role","status");
  const actions=el("div",null,updates);
  async function check(refresh){
    const status=await api("update_status",{refresh});
    actions.replaceChildren();
    state.textContent="Version "+status.version+" · "+(status.error|| (status.available?status.available+" disponible":"À jour"));
    if(status.available){
      button(actions,"Télécharger et installer",async()=>{
        if(!window.confirm("Installer "+status.available+" et redémarrer Baguette ?"))return;
        const {instance}=await api("update_install",{tag:status.available});
        await waitForRestart(instance,status.available);
      },true);
    }
  }
  button(updates,"Vérifier maintenant",()=>check(true));
  check(false).catch(error=>{state.textContent=error.message;});
}
function save(p) {
  const draft=config,server=guild;
  button(
    p,
    "Enregistrer les réglages",
    async () => {
      await api("save", { config:draft,guild:server });
      draft.revision++;
      note("Réglages enregistrés.");
    },
    true,
  );
}
const textChannels = () => channels.filter((c) => [0, 5].includes(c.type));
function imageSettings() {
  const b = modulePanel("Image Gen","image");
  const account= input(b,"Clé API OpenAI propre à ce serveur (facultative)","password","");
  account.autocomplete="new-password";
  button(b,"Enregistrer la clé du serveur",async()=>{
    if(!account.value.trim())throw Error("Saisis une clé.");
    await api("image_server_key",{key:account.value.trim()}); account.value="";note("Clé du serveur enregistrée.");
  });
  button(b,"Utiliser la clé commune",async()=>{await api("image_server_key",{key:""});account.value="";note("Clé commune sélectionnée.");});
  input(b,"Assistant Image Gen (Terra)","checkbox",config.assistant,v=>config.assistant=v);
  select(
    b,
    "Salon Image Gen",
    channels.filter((ch) => [0, 15].includes(ch.type)),
    config.images,
    (v) => (config.images = v),
  );
  input(
    b,
    "Plafond total du serveur ($)",
    "number",
    config.budget,
    (v) => (config.budget = v),
  ).step = "0.01";
  input(
    b,
    "Autoriser tous les membres du salon",
    "checkbox",
    config.open,
    (v) => (config.open = v),
  );
  checks(b,"Rôles autorisés",roles.filter(r=>r.id!==guild),config.roles,v=>config.roles=v);
  input(
    b,
    "Membres autorisés · identifiants séparés par des virgules",
    "text",
    config.users.join(", "),
    (v) =>
      (config.users = v
        .split(",")
        .map((x) => x.trim())
        .filter(Boolean)),
  );
  const limits = el("div", null, b);
  el("h3", "Plafonds individuels facultatifs", limits);
  const uid = input(limits, "Identifiant du membre", "text", "");
  const limit = input(limits, "Budget personnel ($)", "number", 0);
  const show = () =>
    (output.textContent =
      Object.entries(config.user_limits)
        .map(([id, v]) => id + " · " + usd(v))
        .join(" / ") || "Aucun plafond individuel");
  const output = el("p", null, limits);
  show();
  button(limits, "Fixer le plafond", () => {
    if (!/^\d{1,20}$/.test(uid.value)) throw Error("Identifiant invalide");
    config.user_limits[uid.value] = Number(limit.value);
    show();
  });
  button(limits, "Lever le plafond", () => {
    delete config.user_limits[uid.value];
    show();
  });

}
function dashboard({spent,pending,days,people:members,first}) {
  const server=guild,total=spent+pending;
  const b = section("Budget Image Gen");
  button(b, "Actualiser le suivi", render);
  el("div", usd(spent) + " / " + usd(config.budget), b).className = "metric";
  const meter = el("progress", null, b);
  meter.max = config.budget || 1;
  meter.value = total;
  el(
    "small",
    usd(pending) +
      " réservés · " +
      usd(Math.max(0, config.budget - total)) +
      " disponibles",
    b,
  );
  const stats = section("Activité"),
    controls = el("div", null, stats),
    plot = el("div", null, stats);
  plot.className = "plot";
  const people = section("Répartition par membre"),
    hist = section("Historique");
  let person = "",
    day = "";
  function chart(k) {
    plot.replaceChildren();
    const values = days;
    const max = values.reduce((max,[,a])=>Math.max(max,a[k]),0.001);
    for (const [d, a] of values) {
      const col = button(plot, "", () => {
        day = d;
        return list();
      });
      col.className = "column";
      el("span", k === "cost" ? usd(a[k]) : a[k], col);
      const bar = el("span", null, col);
      bar.className = "bar";
      bar.style.height = Math.max(2, (80 * a[k]) / max) + "px";
      el("span", d.slice(5), col);
    }
  }
  button(controls, "Images", () => chart("count"));
  button(controls, "Dépenses", () => chart("cost"));
  chart("count");
  for (const [uid, a] of members.sort(
    (a, b) => b[1].cost - a[1].cost,
  )) {
    const pct = spent ? (100 * a.cost) / spent : 0;
    button(
      people,
      a.name +
        " · " +
        a.count +
        " images · " +
        usd(a.cost) +
        " · " +
        pct.toFixed(1) +
        " %",
      () => {
        person = uid;
        return list();
      },
    );
    const p = el("progress", null, people);
    p.max = 100;
    p.value = pct;
  }
  button(hist, "Toutes les demandes", () => {
    person = day = "";
    return list();
  });
  const items = el("div", null, hist);
  let generation=0;
  async function list(initial) {
    const version=++generation;
    const load=before=>api("image_history_page",{guild:server,user:person,day,before});
    const page=initial || await load(null);
    if(version!==generation || !items.isConnected)return;
    items.replaceChildren();
    function append(page){
      for (const r of page.rows) {
        const d = el("div", null, items);
        d.className = "item";
        el("strong", r.name + " · " + r.day, d);
        el("p", r.prompt, d);
        el("small", r.status + " · " + usd(r.usd) + " ", d);
        if (r.message) {
          link(
            d,
            "Discord",
            "https://discord.com/channels/" +
              guild +
              "/" +
              r.channel +
              "/" +
              r.message,
          );
          button(d, "Aperçu", async () => {
            if(d.querySelector("img"))return;
            const url = await api("attachment", {
              channel: r.channel,
              message: r.message,
            });
            if (!url) throw Error("Image indisponible");
            const img = el("img", null, d);
            img.alt = r.prompt;
            img.src = url;
          });
        }
      }
      if(page.next){
        const btn=button(items,"Voir la suite",async()=>{
          const more=await load(page.next);
          if(version!==generation || !items.isConnected)return;
          btn.remove();append(more);
        });
      }
    }
    append(page);
    if(!page.rows.length)el("p","Aucune génération pour cette sélection.",items);
  }
  list(first);

}
function artwork(b) {
  input(
    b,
    "Couleur principale",
    "color",
    config.color,
    (v) => (config.color = v),
  );
  const file = input(b, "Fond commun · PNG ou JPEG, 1 Mo maximum", "file", "");
  file.accept = "image/png,image/jpeg";
  file.onchange = async () => {
    const f = file.files[0];
    if (!f) return;
    if (f.size > 1000000) {
      note("Le fond dépasse 1 Mo.");
      return;
    }
    const rd = new FileReader();
    rd.onload=()=>{config.background=rd.result;preview.src=rd.result;preview.hidden=false};
    rd.readAsDataURL(f);
  };
  button(b, "Retirer le fond", () => {
    config.background = "";
    file.value = "";preview.hidden=true;
  });
  const preview=el("img",null,b);preview.alt="Fond commun des profils";preview.hidden=!config.background;
  if(config.background)preview.src=config.background;
}
function welcome(){
  for(const [key,title] of [["welcome","Message de bienvenue"],["anniversary","Anniversaire d’arrivée"]]){
    const p=modulePanel(title,key);
    const field=key==="welcome"?"welcome":"anniversary_channel";
    select(p,"Salon de publication",textChannels(),config[field],v=>config[field]=v);
    if(key==="welcome"){
      if(config.background && !config.common_profiles)input(p,"Utiliser les scènes à la place de l’ancien fond commun","checkbox",config.welcome_gallery,v=>config.welcome_gallery=v);
      input(p,"Message · {membre}, {serveur}","text",config.greeting,v=>config.greeting=v);
      input(p,"Bouton Faire coucou","checkbox",config.wave,v=>config.wave=v);
    }else input(p,"Message · {membre}, {ancienneté}, {serveur}","text",config.anniversary_text,v=>config.anniversary_text=v);
    choice(p,"Ordre des scènes",[["random","Aléatoire"],["cycle","Cyclique"]],config.cyclic.includes(key)?"cycle":"random",v=>toggleItem(config.cyclic,key,v==="cycle"));
    sceneCollection(p,key);
  }
}
function welcomeTest(version) {
  const panel = section("Tester une arrivée ou un anniversaire");
  const target = select(panel, "Salon de test", textChannels(),
    textChannels().find(c => c.name === "test-xp")?.id || "", () => {});
  target.options[0].textContent = "Choisir un salon";
  const search = input(panel, "Rechercher un membre", "search", "");
  const member = select(panel, "Membre à afficher", [], "", () => {});
  member.options[0].textContent = "Choisir un membre";
  function addMember(m) {
    return option(member, m.user.id, (m.nick || m.user.global_name || m.user.username) + " (@" + m.user.username + ")");
  }
  button(panel, "Rechercher", async () => {
    const rows = await api("find_member", {name: search.value.trim()});
    if (revision !== version) return;
    member.length = 1;
    for (const m of rows) addMember(m);
    if (rows.length) member.selectedIndex = 1;
    else note("Aucun membre trouvé.");
  });
  el("p", "Le bot enverra le message enregistré dans ce salon avec une vraie mention.", panel);
  const result = el("p", "", panel);
  button(panel, "Envoyer le message de bienvenue", async () => {
    if (!target.value || !member.value) throw Error("Choisis un salon et un membre.");
    result.replaceChildren();
    const sent = await api("welcome_test", {channel: target.value, member: member.value});
    link(result, sent.image ? "Voir le message dans Discord" : "Voir le message envoyé sans image", sent.link);
  }, true);
  const years = input(panel, "Années à simuler pour l’anniversaire", "number", 1);
  years.min = 1;
  years.max = 100;
  button(panel, "Tester un anniversaire de serveur", async () => {
    if (!target.value || !member.value || !years.checkValidity() || !years.value)
      throw Error("Choisis un membre, un salon et une ancienneté de 1 à 100 ans.");
    result.replaceChildren();
    const sent = await api("anniversary_test", {channel: target.value, member: member.value, years: Number(years.value)});
    link(result, "Voir l’anniversaire de test dans Discord", sent.link);
  });
  api("welcome_test_owner",{guild}).then(owner=>{
    if (owner && revision === version && member.length === 1 && !search.value) addMember(owner).selected = true;
  }).catch(()=>{});
}
function xp() {
  const b=modulePanel("Gains d’expérience","xp");
  select(b,"Salon des montées de rang",textChannels(),config.bot_channel,v=>config.bot_channel=v);
  const selected=config.separate_command_channels?config.command_channels:[...new Set([config.bot_channel,...config.command_channels].filter(Boolean))];
  checks(b,"Salons des commandes et des règles",textChannels(),selected,ids=>{
    config.command_channels=ids;config.separate_command_channels=true;
  });
  const standard=input(b,"XP par message","number",config.xp_default,v=>{
    for(const id in config.xp)if(config.xp[id]===config.xp_default)config.xp[id]=v;
    config.xp_default=v;drawOverrides();
  });
  standard.min=1;
  const eligible=channels.filter(c=>[0,5,15].includes(c.type));
  checks(b,"Salons qui rapportent de l’XP",eligible,Object.keys(config.xp).filter(k=>config.xp[k]>0),ids=>{
    config.xp=Object.fromEntries(ids.map(id=>[id,config.xp[id]||config.xp_default]));drawOverrides();
  });
  const exceptions=details(b,"Montants particuliers par salon",true);
  function drawOverrides(){
    exceptions.replaceChildren();
    for(const [id,n] of Object.entries(config.xp).filter(([,n])=>n!==config.xp_default && n>0)){
      const row=el("div",null,exceptions);row.className="row";
      input(row,channels.find(c=>c.id===id)?.name||id,"number",n,v=>config.xp[id]=v);
      button(row,"Revenir au gain commun",()=>{config.xp[id]=config.xp_default;drawOverrides()});
    }
    const pick=select(exceptions,"Ajouter une exception",eligible.filter(c=>config.xp[c.id]===config.xp_default),"",()=>{});
    const value=input(exceptions,"Gain spécifique","number",config.xp_default+1);
    button(exceptions,"Appliquer au salon",()=>{if(!pick.value||+value.value<=0)throw Error("Choisis un salon et un gain positif.");config.xp[pick.value]=+value.value;drawOverrides()});
  }
  drawOverrides();
  input(b,"Délai entre deux gains (secondes)","number",config.cooldown,v=>config.cooldown=v);
  input(b,"Bonus de création de post","number",config.post_bonus,v=>config.post_bonus=v);
  const p = el("div",null,b); el("h3","Rangs",p);
  input(
    p,
    "Cumuler les rôles gagnés",
    "checkbox",
    config.cumulative,
    (v) => (config.cumulative = v),
  );
  const lines = el("div", null, p);
  function draw() {
    lines.replaceChildren();
    for (const r of config.ranks) {
      const row = el("div", null, lines);
      row.className = "row";
      select(row,"Rôle",roles.filter(x=>x.id!==guild),r.role,v=>{r.role=v;draw()});
      input(row,"Seuil XP","number",r.xp,v=>r.xp=v);
      input(row,"Couleur","color",r.color,v=>r.color=v);
      if(r.role){roleArt(row,r.role);}
      button(row, "Retirer", () => {
        config.ranks = config.ranks.filter((x) => x !== r);
        draw();
      });
    }
  }
  draw();
  button(p, "Republier les règles enregistrées", async () => {
    await api("rules");
    note("Règles publiées.");
  });
  button(p, "Ajouter un palier", () => {
    config.ranks.push({ role: "", xp: 100, color: config.color });
    draw();
  });
  input(p,"Utiliser le fond commun pour tous les profils","checkbox",config.common_profiles,v=>config.common_profiles=v);
  artwork(p);
  const special=details(p,"Bannières spéciales et débutant",true);special.className="assets";
  for(const item of catalog.filter(i=>i.group==="rank"&&i.i>=4)){const tile=assetTile(special,item);if(item.i<8)select(tile,"Rôle associé",roles.filter(r=>r.id!==guild),config.visual_roles[item.slot]??item.default_role,v=>config.visual_roles[item.slot]=v);}
  const adj = section("Progression d’un membre");
  const search=input(adj,"Rechercher par pseudo","search","");
  const found=select(adj,"Membre",[],"",v=>u.value=v);
  found.options[0].textContent="Sélectionner un membre";
  button(adj,"Rechercher le membre",async()=>{
    const members=await api("find_member",{name:search.value.trim()});
    found.length=1;
    for(const m of members)option(found,m.user.id,m.nick||m.user.global_name||m.user.username);
    if(members.length){found.selectedIndex=1;u.value=found.value;}else note("Aucun membre trouvé.");
  });
  const hist=details(adj,"Historique des corrections",true);
  button(hist,"Afficher l’historique",()=>auditLog(hist));
  const u = input(adj, "Identifiant du membre", "text", ""),
    d = input(adj, "Correction XP", "number", 0),
    reason = input(adj, "Motif", "text", "");
  button(adj, "Consulter", async () =>
    note((await api("xp", { user: u.value })).xp + " XP"),
  );
  for(const [label,frozen] of [["Bloquer les gains XP",true],["Reprendre les gains XP",false]]){
    button(adj,label,async()=>note((await api("xp_freeze",{user:u.value,frozen}))?"Gains bloqués.":"Gains autorisés."));
  }
  button(adj, "Appliquer la correction", async () =>
    note(
      (
        await api("adjust", {
          user: u.value,
          delta: Number(d.value),
          reason: reason.value,
        })
      ).xp + " XP",
    ),
  );
}
bootstrap().catch((e) => note(e.message));
async function auditLog(section) {
  const rows = await api("audit");
  const list = section.querySelector("ul") || el("ul", null, section);
  list.replaceChildren();
  for (const r of rows)
    el(
      "li",
      r.at + " UTC · " + r.user + " · " + r.delta + " XP · " + r.reason,
      list,
    );
  if (!rows.length) el("li", "Aucune correction.", list);
}

function toggleItem(list,key,on){
  const i=list.indexOf(key);
  if(on && i<0)list.push(key);
  if(!on && i>=0)list.splice(i,1);
}
function details(parent,title,closed=false){
  const wrap=el("details",null,parent);wrap.open=!closed;
  el("summary",title,wrap);return el("div",null,wrap);
}
function onFirstOpen(body, build) {
  const panel=body.parentElement;
  function opened() {
    if (!panel.open) return;
    panel.removeEventListener("toggle",opened);
    build();
  }
  panel.addEventListener("toggle",opened);
  opened();
}
function choice(parent,label,items,value,change){
  const field=el("select",null,el("label",label,parent));
  for(const [id,name] of items)option(field,id,name);
  field.value=value;field.onchange=()=>change(field.value);
  return field;
}
function modulePanel(title,key,parent=main,enabled=!config.disabled.includes(key),setEnabled=on=>toggleItem(config.disabled,key,!on)){
  const panel=el("section",null,parent), head=el("div",null,panel);
  head.className="module-head";el("h2",title,head);
  const body=el("div",null,panel);body.className="module-body";
  const toggle=input(head,"Activé","checkbox",enabled,on=>{
    setEnabled(on);body.hidden=!on;
    toggle.parentElement.firstChild.textContent=on?"Activé":"Désactivé";
  });
  toggle.setAttribute("role","switch");toggle.setAttribute("aria-label","Activer "+title);
  body.hidden=!toggle.checked;toggle.parentElement.firstChild.textContent=toggle.checked?"Activé":"Désactivé";
  if(key!=="twitch"&&key!=="end")save(head);return body;
}
function checks(parent,title,items,values,change){
  const ids=new Set(values);
  const panel=el("fieldset",null,parent);panel.className="check-panel";
  const legend=el("legend",title,panel),count=el("small",String(ids.size),legend);
  const search=input(panel,"Filtrer","search","");search.placeholder="Nom du salon ou du rôle";
  const list=el("div",null,panel);list.className="checks";
  const parents=new Map(channels.map(c=>[c.id,c.name]));
  for(const item of items){
    const group=parents.get(item.parent_id);
    const check=input(list,item.name,"checkbox",ids.has(item.id),on=>{
      if(on)ids.add(item.id);else ids.delete(item.id);
      count.textContent=ids.size;change([...ids]);
    });
    if(group)el("small",group,check.parentElement);
  }
  search.oninput=()=>{for(const row of list.children)row.hidden=!row.textContent.toLocaleLowerCase().includes(search.value.toLocaleLowerCase())};
  if(!items.length)el("p","Aucun élément disponible sur ce serveur.",list);
}
function visualItem(group,i,name,size){
  return {...catalog.find(x=>x.slot===group+"-"+i),group,i,slot:group+"-"+i,name,size};
}
function assetTile(parent,item,fallback=item,onUpload,onReset){
  const server=guild,tile=el("article",null,parent);tile.className="asset";
  const stage=el("div",null,tile);stage.className="stage";
  const img=el("img",null,stage);img.alt=item.name;img.loading="lazy";img.decoding="async";
  [img.width,img.height]=item.size;
  function show(source, changed=false){
    const preview = source.custom ? "/thumbnails/"+server+"/"+source.group+"/"+source.i+(changed?"?v="+Date.now():"") : source.preview;
    img.src=preview || "/visuals/"+server+"/"+source.group+"/"+source.i+(changed?"?v="+Date.now():"");
  }
  show(item.custom?item:fallback);
  el("strong",item.name,tile);
  const controls=details(tile,"Modifier l’image",true);
  onFirstOpen(controls,()=>{
    const file=input(controls,"Importer une image","file","");file.accept="image/png,image/jpeg,image/webp";
    file.onchange=async()=>{
      const selected=file.files[0];if(!selected)return;
      file.disabled=true;
      try{
        const png=await prepareVisual(selected,item);
        await api("visual_upload",{guild:server,group:item.group,index:item.i,png});
        if(!tile.isConnected || guild!==server)return;
        item.custom=true;catalog=catalog.filter(x=>x.slot!==item.slot).concat(item);
        show(item,true);onUpload?.();note("Image enregistrée.");
      }catch(e){note(e.message)}finally{file.disabled=false;file.value="";}
    };
    button(controls,"Rétablir l’illustration fournie",async()=>{
      await api("visual_reset",{guild:server,group:item.group,index:item.i});
      if(!tile.isConnected || guild!==server)return;
        item.custom=false;const prev=catalog.find(x=>x.slot===item.slot);if(prev)prev.custom=false;
      show(fallback,true);onReset?.();note("Illustration rétablie.");
    });
    if(item.group==="live"){
      const presets=catalog.filter(x=>x.group==="live" && Number(x.i)<3);
      const preset=choice(controls,"Illustration fournie",presets.map(x=>[x.i,x.name]),Number(item.i)<3?item.i:0,()=>{});
      button(controls,"Utiliser cette illustration",async()=>{
        await api("visual_preset",{guild:server,group:"live",index:item.i,source:Number(preset.value)});
        if(!tile.isConnected || guild!==server)return;
        item.custom=true;show(item,true);note("Illustration enregistrée.");
      });
    }
  });
  return tile;
}
function roleArt(row,id){
  const current=config.ranks.find(r=>r.role===id);
  const tier=Math.min(3,new Set(config.ranks.filter(r=>r.xp<current.xp).map(r=>r.xp)).size);
  const rank=catalog.find(x=>x.slot==="rank-"+(config.visual_tiers[id]??tier));
  const item=visualItem("role",id,"Bannière du rôle",[640,224]);
  const rankRef={...rank};const box=assetTile(row,item,rankRef);
  choice(box,"Illustration de base",catalog.filter(x=>x.group==="rank"&&x.i<8).map(x=>[x.i,x.name]),rank.i,v=>{
    config.visual_tiers[id]=+v;Object.assign(rankRef,catalog.find(x=>x.slot==="rank-"+v));
    if(!item.custom)box.querySelector("img").src=(rankRef.custom?"/thumbnails/":"/visuals/")+guild+"/rank/"+v;
  });

}
function sceneCollection(parent,group){
  const wrap=details(parent,"Scènes et position de l’avatar",false),grid=el("div",null,wrap);grid.className="assets";
  const extras=config.extra_scenes[group]??=[];
  const step=20;
  let page=0;
  const pager=el("div",null,wrap);
  const previous=el("button","Scènes précédentes",pager);previous.onclick=()=>{page--;draw()};
  const position=el("span",null,pager);
  const next=el("button","Scènes suivantes",pager);next.onclick=()=>{page++;draw()};
  function draw(){
    grid.replaceChildren();
    const total=10+extras.length;
    const pages=Math.ceil(total/step);
    page=Math.max(0,Math.min(page,pages-1));
    previous.disabled=page===0;next.disabled=page+1===pages;pager.hidden=pages===1;
    position.textContent=" "+(page+1)+" / "+pages+" ";
    for(let offset=page*step;offset<Math.min(total,(page+1)*step);offset++){
      const i=offset<10?offset:extras[offset-10];
      const found=catalog.find(x=>x.slot===group+"-"+i);
      const item=visualItem(group,i,found?.name||"Scène personnalisée "+(offset-9),[640,480]);
      const base=catalog.find(x=>x.slot===group+"-0");
      item.preview??=base.preview;
      const initial=item.bounds||base.bounds;
      const tile=assetTile(grid,item,item,()=>{config.avatar_bounds[item.slot]??=[...initial];update();},()=>{delete config.avatar_bounds[item.slot];update();});
      input(tile,"Inclure dans la rotation","checkbox",!config.visual_hidden.includes(item.slot),on=>toggleItem(config.visual_hidden,item.slot,!on));
      const editor=details(tile,"Placer l’avatar",true), wrap=editor.parentElement;
      const stage=tile.querySelector(".stage"),marker=el("span","☺",stage);marker.className="avatar-marker";
      let sliders=[];
      onFirstOpen(editor,()=>{
        sliders=["Horizontal","Vertical","Taille"].map((label,j)=>{
          const field=input(editor,label,"range",0,v=>{
            const [x,y,w,h]=bounds();
            let next=j===2?[x,y,+v,+v]:[j===0?+v:x,j===1?+v:y,w,h];
            place(next);
          });
          field.min=j===2?12:0;return field;
        });
        button(editor,"Position d’origine",()=>{delete config.avatar_bounds[item.slot];update()});
        update();
      });
      function bounds(){return config.avatar_bounds[item.slot]||initial}
      function place([x,y,w,h]){
        config.avatar_bounds[item.slot]=[Math.round(Math.min(640-w,Math.max(0,x))),Math.round(Math.min(480-h,Math.max(0,y))),w,h];update();
      }
      function update(){
        const [x,y,w,h]=bounds();
        Object.assign(marker.style,{left:x/6.4+"%",top:y/4.8+"%",width:w/6.4+"%",height:h/4.8+"%"});
        marker.hidden=!wrap.open;sliders.forEach((slider,j)=>{slider.max=[640-w,480-h,480][j];slider.value=[x,y,w][j]});
      }
      wrap.ontoggle=update;update();
      marker.onpointerdown=e=>{
        e.preventDefault();marker.setPointerCapture(e.pointerId);
        const box=stage.getBoundingClientRect(),[x,y,w,h]=bounds(),ox=e.clientX,oy=e.clientY;
        marker.onpointermove=ev=>place([x+(ev.clientX-ox)*640/box.width,y+(ev.clientY-oy)*480/box.height,w,h]);
        marker.onlostpointercapture=()=>marker.onpointermove=null;
      };
      if(i>=10)button(tile,"Retirer de la collection",()=>{toggleItem(extras,i,false);delete config.avatar_bounds[item.slot];toggleItem(config.visual_hidden,item.slot,false);draw()});
    }
  }
  draw();
  button(wrap,"Ajouter une scène",()=>{
    const newIndex=10+extras.length;
    extras.push(Date.now());
    page=Math.floor(newIndex/step);
    draw();
    const tile=grid.lastElementChild;
    tile.querySelector("details").open=true;
    tile.scrollIntoView({block:"nearest"});
  });
}
function commandSettings(){
  const p=section("Commandes du serveur");
  const draft=config,server=guild;
  const actions=commandActions.map(([id,title])=>[id,title]);
  const entries=Object.entries(draft.commands).map(([name,rule])=>({name,...structuredClone(rule)}));
  el("p","Renomme ou retire une commande, puis enregistre pour mettre à jour les commandes slash du serveur.",p);
  const list=el("div",null,p);
  function draw(){
    list.replaceChildren();
    for(const entry of entries){
      const card=el("fieldset",null,list);
      const legend=el("legend",entry.name?"/"+entry.name:"Nouvelle commande",card);
      input(card,"Nom après /","text",entry.name,v=>{entry.name=v.trim();legend.textContent="/"+entry.name}).maxLength=32;
      const hint=el("small","",card);
      function describe(){
        const perm=commandActions.find(([action])=>action===entry.action)?.[3];
        const names={2:"Expulser des membres",4:"Bannir des membres",8:"Administrateur",8192:"Gérer les messages",66560:"Voir le salon et lire son historique",[2**34]:"Gérer les fils",[2**51]:"Épingler des messages"};
        hint.textContent=perm?"Permission Discord requise · "+names[perm]:"";
        if(perm && perm!==8 && commandActions.find(([id])=>id===entry.action)[2].includes("channel"))hint.textContent+=". Pour viser un autre salon, il faut être administrateur.";
      }
      choice(card,"Action",actions,entry.action,v=>{entry.action=v;describe()});describe();
      const access=details(card,"Salons et membres autorisés",true);
      access.parentElement.addEventListener("toggle",()=>{
        if(!access.parentElement.open || access.childElementCount)return;
        choice(access,"Où utiliser la commande",[["module","Réglage du module (tout le serveur pour la gestion)"],["all","Tout le serveur"],["selected","Salons sélectionnés"]],entry.scope,v=>{entry.scope=v;rooms.hidden=v!=="selected"});
        const rooms=el("div",null,access);
        checks(rooms,"Salons autorisés",channels.filter(c=>c.type!==4),entry.channels,v=>entry.channels=v);
        rooms.hidden=entry.scope!=="selected";
        choice(access,"Qui peut l’utiliser",[["all","Tout le monde ayant les droits requis"],["selected","Rôles ou membres sélectionnés"]],entry.audience,v=>{entry.audience=v;audience.hidden=v!=="selected"});
        const audience=el("div",null,access);
        checks(audience,"Rôles autorisés",roles.filter(r=>r.id!==server),entry.roles,v=>entry.roles=v);
        input(audience,"Identifiants des membres (séparés par des virgules)","text",entry.users.join(", "),v=>entry.users=v.split(/[\s,]+/).filter(Boolean));
        audience.hidden=entry.audience!=="selected";
      });
      button(card,"Retirer",()=>{entries.splice(entries.indexOf(entry),1);draw()});
    }
  }
  draw();button(p,"Ajouter une commande",()=>{entries.push({name:"",action:"profil",scope:"module",audience:"all",channels:[],roles:[],users:[]});draw();list.lastElementChild.querySelector("input").focus()});
  button(p,"Enregistrer les commandes",async()=>{
    if(entries.some(e=>!/^[a-z0-9_-]{1,32}$/.test(e.name))||new Set(entries.map(e=>e.name)).size!==entries.length)throw Error("Utilise des noms uniques en minuscules, sans espace.");
    const commands=Object.fromEntries(entries.map(({name,...rule})=>[name,rule]));
    await api("save",{guild:server,config:{...draft,commands,aliases:{}}});
    draft.commands=commands;draft.aliases={};draft.revision++;note("Commandes enregistrées sur ce serveur.");
  },true);
}
function twitchSettings(state){
  const server=guild,draft=config;
  const body=modulePanel("Annonces Twitch","twitch");
  const auth=details(body,"Connexion Twitch",!!state.connected);
  el("p",state.state||(state.connected?"Chaîne autorisée":"Connecte ton application Twitch pour écouter les débuts de live."),auth);
  const client=input(auth,"Client ID de l’application Twitch publique","text","");
  const result=el("div",null,auth);
  button(auth,"Connecter Twitch",async()=>{
    const v=await api("twitch_connect",{client:client.value});result.replaceChildren();
    el("p","Code à saisir sur Twitch · "+v.code,result);link(result,"Autoriser sur Twitch",v.url);
  });button(auth,"Actualiser la connexion",render);
  el("h3","Publication du direct",body);
  const target=state.target||{},login=input(body,"Chaîne Twitch","text",target.login||"");
  let rooms=target.channels??[target.channel].filter(Boolean),pings=target.roles??[target.role].filter(Boolean);
  checks(body,"Salons des annonces",textChannels(),rooms,v=>rooms=v);
  checks(body,"Rôles à notifier",roles.filter(r=>r.id!==guild),pings,v=>pings=v);
  const message=el("textarea",null,el("label","Message d’annonce",body));message.maxLength=1975;message.value=state.message||"";
  const copy=()=>({login:login.value,channels:rooms,roles:pings,channel:rooms[0]||"",role:pings[0]||""});
  const orig=JSON.stringify(copy()),originalMessage=message.value;
  const panel=body.parentElement;
  let savedTarget=orig,savedMessage=originalMessage;

  const rules=details(body,"Affiches et critères de sélection",false);
  el("p","La première affiche dont tous les critères correspondent est utilisée. Une affiche sans critère convient à tous les directs.",rules);
  const initial=[2,1,0].filter(i=>i!==2||config.live_weekday>=0).map(i=>({
    slot:i,title:config.live_headings[i],category:i===1?config.live_dev_category:"",date:"",weekday:i===2?config.live_weekday:null
  }));
  const rows=config.live_rules??initial,grid=el("div",null,rules);
  const days=["Lundi","Mardi","Mercredi","Jeudi","Vendredi","Samedi","Dimanche"];
  let selector;
  function draw(){
    grid.replaceChildren();
    rows.forEach((r,i)=>{
      const article=el("div",null,grid);article.className="poster-rule";
      assetTile(article,visualItem("live",r.slot,r.title||"Nouvelle affiche",[960,320]));
      const fields=el("div",null,article);
      input(fields,"Titre de rubrique","text",r.title,v=>{r.title=v;article.querySelector("strong").textContent=v;refreshOptions()}).maxLength=40;
      choice(fields,"Jour · heure de Paris",[["","Tous les jours"],...days.map((day,index)=>[index,day])],r.weekday??"",v=>r.weekday=v===""?null:+v);
      input(fields,"Catégorie Twitch","text",r.category,v=>r.category=v).placeholder="Toutes";
      input(fields,"Date précise","date",r.date,v=>r.date=v);
      const actions=el("div",null,fields);actions.className="actions";
      if(i>0)button(actions,"Monter",()=>{[rows[i-1],rows[i]]=[r,rows[i-1]];draw()});
      if(i+1<rows.length)button(actions,"Descendre",()=>{[rows[i+1],rows[i]]=[r,rows[i+1]];draw()});
      button(actions,"Retirer",()=>{rows.splice(i,1);draw()});
    });
    refreshOptions();
  }
  function refreshOptions(){if(!selector)return;const prev=selector.value;selector.replaceChildren();for(const r of rows)option(selector,r.slot,r.title);if(rows.some(r=>String(r.slot)===prev))selector.value=prev}
  draw();button(rules,"Ajouter une affiche",()=>{rows.unshift({slot:Date.now(),title:"Nouvelle rubrique",weekday:null,category:"",date:""});draw()});
  const end=modulePanel("Fin du live","end",body);
  choice(end,"Publication",[["edit","Modifier l’annonce du direct"],["new","Publier un nouveau message"]],config.end_mode,v=>config.end_mode=v);
  input(end,"Message de fin","text",config.end_text,v=>config.end_text=v);
  input(end,"Bouton vers la rediffusion disponible","checkbox",config.end_button,v=>config.end_button=v);
  input(end,"Texte ajouté avec la rediffusion","text",config.replay_text,v=>config.replay_text=v);
  const tagOptions=el("div",null,end);
  const selectImage=choice(end,"Image de fin",[["none","Aucune image"],["plain","Affiche du direct"],["tag","Affiche avec superposition"]],config.end_image,v=>{config.end_image=v;tagOptions.hidden=v!=="tag"});
  end.insertBefore(selectImage.parentElement,tagOptions);tagOptions.hidden=config.end_image!=="tag";
  const tags=details(tagOptions,"Superpositions disponibles",true);tags.className="assets";
  for(const item of catalog.filter(x=>x.group==="tag")){
    const box=assetTile(tags,item);
    input(box,"Inclure dans le tirage","checkbox",!config.visual_hidden.includes(item.slot),on=>toggleItem(config.visual_hidden,item.slot,!on));
  }
  button(panel.firstElementChild,"Enregistrer les réglages Twitch",async()=>{
    const dest=JSON.stringify(copy());
    if(dest!==savedTarget){await api("twitch_target",{...copy(),guild:server});savedTarget=dest}
    if(message.value!==savedMessage){await api("twitch_message",{guild:server,message:message.value});savedMessage=message.value}
    if(draft.live_rules||JSON.stringify(rows)!==legacyRules)draft.live_rules=rows;
    await api("save",{guild:server,config:draft});draft.revision++;note("Réglages Twitch enregistrés.");
  },true);
  const legacyRules=JSON.stringify(initial);
  const test=section("Tester une affiche");
  const dest=select(test,"Salon de test",textChannels(),textChannels().find(c=>c.name==="test-xp")?.id||"",()=>{});
  selector=choice(test,"Affiche",[],"",()=>{});refreshOptions();
  const title=input(test,"Titre du direct","text","Notre prochain live"),category=input(test,"Catégorie","text","Software and Game Development");
  const img=el("img",null,test);img.alt="Affiche de test";img.hidden=true;
  const sample=()=>{const r=rows.find(r=>String(r.slot)===selector.value);if(!r)throw Error("Ajoute une affiche.");return {slot:r.slot,heading:r.title,theme:["gaming","dev","sunday"][r.slot]||"gaming",title:title.value,category:category.value}};
  for(const [label,ended] of [["Aperçu du direct",false],["Aperçu de la fin",true]])button(test,label,async()=>{
    if(ended&&(config.disabled.includes("end")||config.end_image==="none")){img.hidden=true;note(config.disabled.includes("end")?"Fin du live désactivée.":config.end_text);return}
    img.src=await api("twitch_preview",{...sample(),ended,image:config.end_image});img.hidden=false;
  });
  button(test,"Envoyer le test sans notification",async()=>{
    if(!dest.value)throw Error("Choisis le salon de test.");
    const v=await api("twitch_test",{...sample(),channel:dest.value});
    link(test,"Voir le test dans Discord","https://discord.com/channels/"+guild+"/"+dest.value+"/"+v.message);
  });
}
async function prepareVisual(file, item) {
  if(!file || !["image/png","image/jpeg","image/webp"].includes(file.type)) throw Error("Choisis une image PNG, JPEG ou WebP.");
  const source=await createImageBitmap(file);
  const canvas=document.createElement("canvas");
  [canvas.width,canvas.height]=item.size;
  const ctx=canvas.getContext("2d");
  const contain=item.group==="tag" || (item.group==="rank" && item.i===8);
  const scale=(contain?Math.min:Math.max)(canvas.width/source.width,canvas.height/source.height);
  const w=source.width*scale,h=source.height*scale;
  ctx.drawImage(source,(canvas.width-w)/2,(canvas.height-h)/2,w,h);
  source.close();
  return canvas.toDataURL("image/png").split(",")[1];
}
function moderationSettings(){
  const p=config.moderation;
  if(!p)return;
  const alert=section("Alertes staff");
  select(alert,"Salon des alertes et de la commande d’infractions",textChannels(),p.alert_channel,v=>p.alert_channel=v);
  save(alert);
  const body=modulePanel("Modération par mots-clés","moderation",main,p.enabled,on=>{p.enabled=on});
  // Older configurations stored a single action and an optional ban threshold.
  if(!p.tiers){
    const count=p.default.action==="warn"?1:(p.ban_after||1);
    p.tiers=Array.from({length:count},()=>({...p.default}));
    if(p.ban_after && p.default.action!=="warn")p.tiers[count-1].action="ban";
    p.ban_after=null;
  }
  function response(parent,r){
    const actions=[["warn","Avertir"],["timeout","Exclure temporairement"],["kick","Expulser du serveur"],["ban","Bannir du serveur"]];
    const action=select(parent,"Sanction au seuil",actions.map(([id,name])=>({id,name})),r.action,v=>{r.action=v;draw()});
    action.options[0].remove();
    input(parent,"Nombre d’infractions avant sanction (1 = immédiate)","number",r.threshold,v=>r.threshold=v);
    if(r.action==="timeout")input(parent,"Durée de l’exclusion en minutes","number",r.minutes,v=>r.minutes=v);
  }
  function draw(){
    body.replaceChildren();
    el("p","Active Message Content Intent dans le portail Discord. Baguette doit pouvoir gérer les messages et appliquer les sanctions choisies.",body);
    el("h3","Infractions et avertissements",body);
    el("p","Un message contenant un mot ou une phrase interdite compte pour une infraction. Le membre est averti par MP et le staff reçoit une alerte.",body);
    checks(body,"Salons et catégories exclus",channels.filter(c=>[0,2,4,5,13,15,16].includes(c.type)).map(c=>c.type===4?{...c,name:"Catégorie · "+c.name}:c),p.excluded_channels??[],v=>p.excluded_channels=v);
    el("small","Exclure une catégorie protège aussi ses salons, fils et posts de forum. Les alertes du bot peuvent toujours y être publiées.",body);
    const template=el("textarea",null,el("label","Message privé envoyé au membre",body));
    template.value=p.dm;template.maxLength=1500;template.oninput=()=>p.dm=template.value;
    el("small","Variables : {salon}, {nombre}, {seuil}, {total}, {sanction}.",body);
    input(body,"Supprimer les messages concernés","checkbox",p.delete,v=>p.delete=v);
    input(body,"Oublier les avertissements après ce nombre de jours sans infraction","number",p.days,v=>p.days=v);

    el("p","Les infractions se cumulent par membre. Chaque message compte une fois. Les mots et phrases sont reconnus en entier, quelle que soit la casse.",body);
    for(const rule of p.rules){
      const row=el("fieldset",null,body);
      input(row,"Mot ou phrase","text",rule.term,v=>rule.term=v);
      input(row,"Sanction spécifique","checkbox",!!rule.response,v=>{rule.response=v?{...p.tiers[0]}:null;draw()});
      if(rule.response)response(row,rule.response);
      button(row,"Retirer",()=>{p.rules.splice(p.rules.indexOf(rule),1);draw()});
    }
    button(body,"Ajouter une expression",()=>{p.rules.push({term:"",response:null});draw();body.querySelector("fieldset:last-of-type input")?.focus()});
    el("h3","Paliers de sanction",body);
    el("p","Chaque seuil compte les nouvelles infractions depuis le palier précédent. Le dernier palier se répète. Une mesure spécifique à un mot remplace celle du palier en cours.",body);
    p.tiers.forEach((tier,i)=>{
      const row=el("fieldset",null,body);el("legend","Palier "+(i+1),row);
      response(row,tier);
      if(i>0)button(row,"Monter",()=>{[p.tiers[i-1],p.tiers[i]]=[tier,p.tiers[i-1]];draw()});
      if(i+1<p.tiers.length)button(row,"Descendre",()=>{[p.tiers[i+1],p.tiers[i]]=[tier,p.tiers[i+1]];draw()});
      if(p.tiers.length>1)button(row,"Retirer ce palier",()=>{p.tiers.splice(i,1);draw()});
    });
    if(p.tiers.length<100)button(body,"Ajouter un palier",()=>{p.tiers.push({threshold:3,action:"timeout",minutes:10});draw();body.querySelector("fieldset:last-of-type select")?.focus()});
  }
  draw();
  raidSettings(p);
  moderationHistory();
  purgeSettings();
}
function raidSettings(policy){
  policy.raid??={enabled:false,alert_only:true,window_ms:1000,channels:3,exempt_channels:[],exempt_users:[],exempt_roles:[]};
  const raid=policy.raid;
  const body=modulePanel("Anti-raid","moderation",main,raid.enabled,on=>{raid.enabled=on});
  el("p","Détecte un compte qui publie dans plusieurs salons distincts. En mode test, seule une alerte est envoyée.",body);
  input(body,"Nombre de salons distincts","number",raid.channels,v=>raid.channels=v);
  input(body,"Fenêtre en millisecondes","number",raid.window_ms,v=>raid.window_ms=v);
  const mode=select(body,"Réponse à une détection",[{id:"alert",name:"Alerte seule"},{id:"kick",name:"Expulser du serveur"}],raid.alert_only?"alert":"kick",v=>raid.alert_only=v==="alert");
  mode.options[0].remove();
  checks(body,"Salons exemptés",channels.filter(c=>c.type!==4),raid.exempt_channels,v=>raid.exempt_channels=v);
  checks(body,"Rôles exemptés",roles.filter(r=>r.id!==guild),raid.exempt_roles,v=>raid.exempt_roles=v);
  input(body,"Identifiants des comptes exemptés (séparés par des virgules)","text",raid.exempt_users.join(", "),v=>raid.exempt_users=v.split(",").map(x=>x.trim()).filter(Boolean));
}
function moderationHistory(){
  const panel=section("Journal de modération");
  const targetGuild=guild;
  const log=el("ol",null,panel);
  let before;
  const more=button(panel,"Afficher les actions précédentes",async()=>load(false));
  more.hidden=true;
  const load=async reset=>{
    const rows=await api("moderation_history",{guild:targetGuild,before:reset?undefined:before});
    if(reset)log.replaceChildren();
    if(reset&&!rows.length)el("li","Aucune action détaillée enregistrée.",log);
    for(const row of rows){
      const item=el("li",null,log);
      el("strong",`${row.action} · ${new Date(row.at*1000).toLocaleString("fr-FR")}`,item);
      const target=row.name?`${row.name} (${row.user})`:row.user||"Tous les auteurs";
      el("p",[target,row.source,row.reason].filter(Boolean).join(" · "),item);
      el("p",row.result,item);
    }
    before=rows.at(-1)?.id;
    more.hidden=rows.length<30;
  };
  button(panel,"Afficher ou actualiser le journal",()=>load(true));
}
function purgeSettings(){
  const panel=section("Suppression de masse");
  const targetGuild=guild;
  const pseudo=input(panel,"Pseudo","text","");
  pseudo.autocomplete="off";
  el("p","Si ce champ est vide, la suppression s’applique à tous les auteurs.",panel);
  const suggestions=el("div",null,panel);
  const feedback=el("p","",panel);
  feedback.setAttribute("role","status");
  let selected=null, timer, request=0;
  pseudo.oninput=()=>{
    selected=null;
    const revision=++request;
    clearTimeout(timer);
    suggestions.replaceChildren();
    feedback.textContent="";
    const query=pseudo.value.trim();
    if(!query||/^\d{17,20}$/.test(query))return;
    timer=setTimeout(async()=>{
      try{
        const matches=await api("purge_members",{guild:targetGuild,query});
        if(revision!==request||!panel.isConnected)return;
        if(!matches.length)feedback.textContent="Aucun pseudo correspondant.";
        for(const match of matches){
          button(suggestions,`${match.name} (@${match.username})`,()=>{
            selected=match;
            pseudo.value=match.name;
            suggestions.replaceChildren();
            feedback.textContent=`Membre sélectionné · @${match.username}`;
            pseudo.focus();
          });
        }
      }catch(error){
        if(revision===request)feedback.textContent=error.message;
      }
    },180);
  };
  const room=select(panel,"Salon",channels.filter(c=>[0,2,5,10,11,12,13].includes(c.type)),"",()=>{});
  room.options[0].textContent="Tous les salons";
  const amount=input(panel,"Supprimer les messages publiés au cours des dernières…","number",2);
  amount.min=1;
  amount.step=1;
  const units=[{id:"1",name:"Secondes"},{id:"60",name:"Minutes"},{id:"3600",name:"Heures"},{id:"86400",name:"Jours"}];
  const unit=select(panel,"Unité",units,"60",()=>{});
  unit.options[0].remove();
  const result=el("p","",panel);
  result.setAttribute("role","status");
  const details=el("ul",null,panel);
  const preview=el("div",null,panel);
  button(panel,"Afficher l’aperçu",async()=>{
    const seconds=Number(amount.value)*Number(unit.value);
    const typed=pseudo.value.trim();
    const author=selected?.id||typed;
    if(!Number.isSafeInteger(seconds)||seconds<=0||!amount.checkValidity())return note("Durée invalide.");
    if(author&&!/^\d{17,20}$/.test(author))return note("Sélectionne un membre parmi les suggestions.");
    const args={guild:targetGuild,seconds,user:author,channel:room.value};
    const period=`${amount.value} ${unit.selectedOptions[0].text.toLowerCase()}`;
    const roomName=room.selectedOptions[0].text;
    const label=selected?`${selected.name} (@${selected.username})`:author;
    preview.replaceChildren();
    details.replaceChildren();
    result.textContent="Recherche des messages…";
    let report;
    try {report=await api("purge_preview",args);}
    catch(error){result.textContent=error.message;return;}
    result.textContent=`${report.messages.length} message(s) dans l’aperçu${report.capped?" · limite de 200 atteinte":""}.`;
    for(const error of report.errors)el("li",error,details);
    if(!report.messages.length)return;
    el("p",`${label||"Tous les auteurs"} · ${roomName} · ${period}`,preview);
    const list=el("ol",null,preview);
    list.className="purge-preview-list";
    for(const message of report.messages){
      const row=el("li",null,list);
      el("strong",`${message.author} · #${message.name} · ${new Date(message.timestamp).toLocaleString("fr-FR")}`,row);
      el("p",message.content||"Aucun texte",row);
      if(message.attachments.length)el("p",`Pièces jointes : ${message.attachments.join(", ")}`,row);
      if(message.embeds)el("p",`${message.embeds} encart(s)`,row);
    }
    const reportToken=report.token;
    const open=button(preview,"Supprimer les messages de cet aperçu…",()=>{
    const {dialog,frame}=projectionDialog(panel,"Confirmer la suppression",open);
    const head=el("header",null,frame);
    head.tabIndex=-1;
    head.setAttribute("autofocus","");
    el("h2","Confirmer la suppression",head);
    el("p",report.messages.length===1
      ?"Veux-tu vraiment supprimer le message ci-dessous ?"
      :`Veux-tu vraiment supprimer les ${report.messages.length} messages ci-dessous ?`,head);
    el("p","Cette action est irréversible.",head);
    const recap=list.cloneNode(true);
    recap.classList.add("purge-confirmation-list");
    frame.append(recap);
    const actions=el("footer",null,frame);
    button(actions,"Annuler",()=>dialog.close());
    button(actions,"Supprimer",async()=>{
      open.disabled=true;
      dialog.close();
      preview.replaceChildren();
      result.textContent="Purge en cours…";
      try{
        const report=await api("purge_messages",{guild:targetGuild,token:reportToken,confirmed:true});
        result.textContent=`${report.deleted} message(s) supprimé(s)${report.errors.length||details.childElementCount?" · purge partielle":""}.`;
        for(const error of report.errors)el("li",error,details);
      }catch(error){result.textContent=error.message;}
      finally{open.disabled=false;}
    },true);
    dialog.showModal();
    });
  });
}
