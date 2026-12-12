// Dreamore Вики: всё на одной странице, разделы по адресу после #.
// Данные: wiki/data/minerals.json (выгружает игра) и атлас иконок игры.
"use strict";

const RARITY = ["", "Обычный", "Необычный", "Редкий", "Очень редкий", "Легендарный"];
const GROUP_ORDER = ["Руды шахты", "Редкие минералы", "Кристаллы витрины", "Особые"];
const GROUP_ABOUT = {
  "Руды шахты": "То, что чаще всего попадается в шахте и на выходах руды.",
  "Редкие минералы": "Настоящие редкие минералы. Часть уже растёт в подводных туннелях.",
  "Кристаллы витрины": "Красивые кристаллы. Почти все пока получаются только командой /summon.",
  "Особые": "Минералы своих мест: янтарь и сера.",
};

const state = { data: null, icons: {}, byId: {}, places: {}, filter: "all", query: "", fishIcons: {}, fishById: {}, home: "all", pics: {} };

const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const pct = (x) => {
  const v = x * 100;
  return (v >= 10 ? v.toFixed(0) : v >= 1 ? v.toFixed(1) : v.toFixed(2)).replace(".", ",") + " %";
};
const icon = (id, cls = "") => `<img class="pix ${cls}" src="${state.icons[id] || ""}" alt="">`;
const rarity = (r) => `<span class="badge r${r}">${RARITY[r] || r}</span>`;

// ---------- загрузка ----------

async function loadIcons() {
  const [ron, img] = await Promise.all([
    fetch("/assets/textures/icons_atlas.ron").then((r) => r.text()),
    new Promise((ok, fail) => {
      const i = new Image();
      i.onload = () => ok(i);
      i.onerror = fail;
      i.src = "/assets/textures/icons_atlas.png";
    }),
  ]);
  const re = /"([a-z0-9_]+)"\s*:\s*\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\)/g;
  const cv = document.createElement("canvas");
  const cx = cv.getContext("2d");
  for (const m of ron.matchAll(re)) {
    const [, id, x, y, w, h] = m;
    cv.width = +w;
    cv.height = +h;
    cx.clearRect(0, 0, cv.width, cv.height);
    cx.drawImage(img, +x, +y, +w, +h, 0, 0, +w, +h);
    state.icons[id] = cv.toDataURL();
  }
}

async function load() {
  const [data] = await Promise.all([fetch("data/minerals.json", { cache: "no-store" }).then((r) => r.json()), loadIcons()]);
  state.data = data;
  for (const m of data.minerals) {
    m.where = [];
    state.byId[m.id] = m;
  }
  for (const f of data.fish || []) {
    state.fishById[f.id] = f;
    state.fishIcons[f.id] = rgbaUrl(f.icon);
    state.fishIcons["cooked_" + f.id] = rgbaUrl(f.cooked_icon);
  }
  // Картинки минералов (снимки из игры, scripts\mineral_pics.ps1): есть не у всех.
  try {
    state.pics = await fetch("img/minerals/index.json", { cache: "no-store" }).then((r) => (r.ok ? r.json() : {}));
  } catch (_) {
    state.pics = {};
  }
  for (const p of data.places) {
    state.places[p.id] = p;
    p.minerals.sort((a, b) => b[1] - a[1]);
    for (const [id, chance] of p.minerals) state.byId[id]?.where.push({ place: p, chance });
  }
}

/// Иконка рыбы: игра рисует её кодом и отдаёт [ширина, высота, RGBA в base64].
function rgbaUrl(icon) {
  if (!icon) return "";
  const [w, h, b64] = icon;
  const bin = atob(b64);
  const cv = document.createElement("canvas");
  cv.width = w;
  cv.height = h;
  const cx = cv.getContext("2d");
  const img = cx.createImageData(w, h);
  for (let i = 0; i < bin.length && i < img.data.length; i++) img.data[i] = bin.charCodeAt(i);
  cx.putImageData(img, 0, 0);
  return cv.toDataURL();
}

const fishIcon = (id, cls = "") => `<img class="pix ${cls}" src="${state.fishIcons[id] || ""}" alt="">`;

// ---------- страницы ----------

function home() {
  const d = state.data;
  const biomes = [...new Set(d.places.map((p) => p.biome))];
  const found = d.minerals.filter((m) => m.where.length).length;
  const pick = d.minerals[Math.floor(Math.random() * d.minerals.length)];
  const placeCards = d.places
    .map(
      (p) => `<a class="card" href="#/place/${p.id}">
        <h3>${esc(p.name)}</h3><p><span class="biome">${esc(p.biome)}</span></p>
        <div class="icons-row">${p.minerals.slice(0, 8).map(([id]) => icon(id)).join("")}</div></a>`
    )
    .join("");
  return `
    <div class="hero">
      <div>
        <h1>Добро пожаловать в <span class="px">Dreamore</span> Вики</h1>
        <p class="lead">Dreamore — игра про остров, добычу минералов и подводные туннели.
        Здесь собраны все минералы игры: как они выглядят, насколько редкие, сколько стоят и где их искать.</p>
        <div class="stat">
          <div><b>${d.minerals.length}</b><span>минералов</span></div>
          <div><b>${found}</b><span>встречаются в мире</span></div>
          <div><b>${d.places.length}</b><span>мест</span></div>
          <div><b>${biomes.length}</b><span>биомов</span></div>
        </div>
        <p><a href="#/minerals">Все минералы →</a> &nbsp; <a href="#/places">Где искать →</a></p>
      </div>
      <aside class="infobox" style="--glow:${pick.glow}66; float:none; margin:0; width:auto">
        <div class="infobox-title">Случайный минерал</div>
        <a class="infobox-img" href="#/mineral/${pick.id}">${icon(pick.id)}</a>
        <table><tr><th>Название</th><td><a href="#/mineral/${pick.id}">${esc(pick.name)}</a></td></tr>
        <tr><th>Редкость</th><td>${rarity(pick.rarity)}</td></tr></table>
      </aside>
    </div>
    <h2>Места</h2>
    <div class="cards">${placeCards}</div>`;
}

function tile(m) {
  const where = m.where.length ? esc(m.where[0].place.biome) : "пока нет в мире";
  return `<a class="tile" href="#/mineral/${m.id}">${icon(m.id)}
    <span><b>${esc(m.name)}</b><small>${rarity(m.rarity)}<span class="muted">${where}</span></small></span></a>`;
}

function minerals() {
  const d = state.data;
  const filters = [["all", "Все"], ["found", "Есть в мире"], ...d.places.map((p) => [p.id, p.name])];
  const chips = filters.map(([id, name]) => `<button class="chip${state.filter === id ? " on" : ""}" data-filter="${id}">${esc(name)}</button>`).join("");
  const keep = (m) =>
    state.filter === "all" || (state.filter === "found" ? m.where.length > 0 : m.where.some((w) => w.place.id === state.filter));
  let body = "";
  for (const g of GROUP_ORDER) {
    const list = d.minerals.filter((m) => m.group === g && keep(m));
    if (!list.length) continue;
    body += `<div class="group-title">${esc(g)} <span class="muted" style="font-size:14px">(${list.length})</span></div>
      <p class="muted" style="margin-top:-6px">${esc(GROUP_ABOUT[g] || "")}</p>
      <div class="grid">${list.map(tile).join("")}</div>`;
  }
  return `<h1>Минералы</h1>
    <p class="lead">Нажми на минерал, чтобы открыть его страницу. Фильтр сверху показывает, что есть в нужном месте.</p>
    <div class="filters" role="group" aria-label="Фильтр по месту">${chips}</div>${body || '<p class="muted">Ничего не нашлось.</p>'}`;
}

function mineral(id) {
  const m = state.byId[id];
  if (!m) return notFound();
  const all = state.data.minerals;
  const k = all.indexOf(m);
  const prev = all[(k - 1 + all.length) % all.length];
  const next = all[(k + 1) % all.length];
  const price = m.price ? `${m.price[0]}–${m.price[1]} $` : "не продаётся";
  const biomes = [...new Set(m.where.map((w) => w.place.biome))];
  const whereRows = m.where
    .map(
      (w) => `<tr><td><a href="#/place/${w.place.id}">${esc(w.place.name)}</a></td><td><span class="biome">${esc(w.place.biome)}</span></td>
        <td><div class="bar"><i style="width:${Math.max(4, Math.round(w.chance * 160))}px"></i><span>${pct(w.chance)}</span></div></td></tr>`
    )
    .join("");
  const where = m.where.length
    ? `<p>Шанс в таблице: насколько часто выступ руды (или находка) в этом месте окажется именно этим минералом.</p>
       <table class="wt"><tr><th>Место</th><th>Биом</th><th>Шанс</th></tr>${whereRows}</table>`
    : `<p>В мире этот минерал пока не встречается. Получить его можно только командой <code>/summon nugget ${esc(m.id)}</code> (нужны читы).</p>`;
  return `<div class="crumbs"><a href="#/minerals">Минералы</a> › ${esc(m.group)}</div>
    <h1>${esc(m.name)}</h1>
    <div class="article">
      <aside class="infobox" style="--glow:${m.glow}66">
        <div class="infobox-title">${esc(m.name)}</div>
        <div class="infobox-img">${icon(m.id)}</div>
        <table>
          <tr><th>Группа</th><td>${esc(m.group)}</td></tr>
          <tr><th>Редкость</th><td>${rarity(m.rarity)}</td></tr>
          <tr><th>Цена</th><td>${price}</td></tr>
          <tr><th>Цвет</th><td><span class="swatch" style="background:${m.color}"></span>${m.color}</td></tr>
          <tr><th>Свечение</th><td><span class="swatch" style="background:${m.glow}"></span>${m.glow}</td></tr>
          <tr><th>Биом</th><td>${biomes.length ? biomes.map((b) => `<span class="biome">${esc(b)}</span>`).join(" ") : '<span class="muted">нет</span>'}</td></tr>
          <tr><th>ID в игре</th><td><code>${esc(m.id)}</code></td></tr>
        </table>
      </aside>
      <p class="lead">${esc(m.about)}</p>
      <h2>Как выглядит</h2>
      <p>Самородок цвета <span class="swatch" style="background:${m.color}"></span><b>${m.color}</b>, в темноте кристалл отсвечивает
        <span class="swatch" style="background:${m.glow}"></span><b>${m.glow}</b>. Чем крупнее кристалл, тем он дороже: цена ${price}.</p>
      <h2>Где найти</h2>
      ${where}
      <div class="pager">
        <a href="#/mineral/${prev.id}">← ${icon(prev.id)} ${esc(prev.name)}</a>
        <a href="#/mineral/${next.id}">${esc(next.name)} ${icon(next.id)} →</a>
      </div>
      <div class="cats">Категории: <a href="#/minerals">Минералы</a> <span class="badge r${m.rarity}">${RARITY[m.rarity]}</span>
        ${biomes.map((b) => `<span class="biome">${esc(b)}</span>`).join(" ")}</div>
    </div>`;
}

function placeBlock(p, full) {
  const rows = p.minerals
    .map(([id, c]) => {
      const m = state.byId[id];
      return `<tr><td><a class="cell-min" href="#/mineral/${id}">${icon(id)}${esc(m ? m.name : id)}</a></td>
        <td>${m ? rarity(m.rarity) : ""}</td>
        <td><div class="bar"><i style="width:${Math.max(4, Math.round(c * 160))}px"></i><span>${pct(c)}</span></div></td></tr>`;
    })
    .join("");
  const title = full ? `<h1>${esc(p.name)}</h1>` : `<h2><a href="#/place/${p.id}">${esc(p.name)}</a></h2>`;
  return `<section class="place" id="${p.id}">
    <div class="place-head">${title}<span class="biome">${esc(p.biome)}</span></div>
    <p>${esc(p.about)}</p>
    <table class="wt"><tr><th>Минерал</th><th>Редкость</th><th>Шанс</th></tr>${rows}</table></section>`;
}

function places() {
  const biomes = [...new Set(state.data.places.map((p) => p.biome))];
  let body = "";
  for (const b of biomes) {
    body += state.data.places.filter((p) => p.biome === b).map((p) => placeBlock(p, false)).join("");
  }
  return `<h1>Места</h1>
    <p class="lead">Где в мире Dreamore растут минералы. Шанс показывает, как часто выступ или находка окажется этим минералом.</p>${body}`;
}

function place(id) {
  const p = state.places[id];
  if (!p) return notFound();
  return `<div class="crumbs"><a href="#/places">Места</a> › ${esc(p.biome)}</div>${placeBlock(p, true)}`;
}

// Список минералов в столбик: картинка, иконка, название, редкость, цена.
function list() {
  const rows = state.data.minerals
    .map((m) => {
      const pic = state.pics[m.id]
        ? `<img class="pic" src="img/minerals/${state.pics[m.id]}" alt="">`
        : `<span class="pic none" style="--c:${m.color};--g:${m.glow}"></span>`;
      const price = m.price ? `${m.price[0]}–${m.price[1]} $` : '<span class="muted">не продаётся</span>';
      return `<a class="row" href="#/mineral/${m.id}">${pic}${icon(m.id, "ic")}
        <span class="nm"><b>${esc(m.name)}</b><small class="muted">${esc(m.group)}</small></span>
        <span class="rr">${rarity(m.rarity)}</span><span class="pr">${price}</span></a>`;
    })
    .join("");
  return `<h1>Список минералов</h1>
    <p class="lead">Все минералы игры в одном столбике: снимок из игры, иконка, название, редкость и цена. Нажми на строку — откроется страница минерала.</p>
    <div class="mlist"><div class="row head"><span class="pic"></span><span class="ic">Иконка</span><span class="nm">Название</span><span class="rr">Редкость</span><span class="pr">Цена</span></div>${rows}</div>`;
}

// Бестиарий рыб: категории — биомы.
function fishPage() {
  const d = state.data;
  const homes = d.homes || [];
  const chips = [["all", "Все"], ...homes.map((h) => [h.id, h.name])]
    .map(([id, name]) => `<button class="chip${state.home === id ? " on" : ""}" data-home="${id}">${esc(name)}</button>`)
    .join("");
  let body = "";
  for (const h of homes) {
    if (state.home !== "all" && state.home !== h.id) continue;
    const list = d.fish.filter((f) => f.home === h.id).sort((a, b) => a.rarity - b.rarity || a.name.localeCompare(b.name, "ru"));
    body += `<div class="group-title">${esc(h.name)} <span class="muted" style="font-size:14px">(${list.length})</span></div>
      <div class="grid">${list
        .map(
          (f) => `<a class="tile" href="#/fish/${f.id}">${fishIcon(f.id)}
          <span><b>${esc(f.name)}</b><small>${rarity(f.rarity)}<span class="muted">${f.mass[0]}–${f.mass[1]} кг</span></small></span></a>`
        )
        .join("")}</div>`;
  }
  return `<h1>Рыбы</h1>
    <p class="lead">Бестиарий рыб и водных жителей. Категории — биомы: море у Пальмового острова и пруды с речками Янтарного Леса.</p>
    <div class="filters" role="group" aria-label="Биом">${chips}</div>${body}`;
}

function fish(id) {
  const f = state.fishById[id];
  if (!f) return notFound();
  const home = (state.data.homes || []).find((h) => h.id === f.home);
  const depth = f.depth > 0 ? `от ${f.depth} м` : "любая";
  return `<div class="crumbs"><a href="#/fish">Рыбы</a> › ${esc(home ? home.name : f.home)}</div>
    <h1>${esc(f.name)}</h1>
    <div class="article">
      <aside class="infobox">
        <div class="infobox-title">${esc(f.name)}</div>
        <div class="infobox-img">${fishIcon(f.id)}</div>
        <table>
          <tr><th>Биом</th><td><span class="biome">${esc(home ? home.name : f.home)}</span></td></tr>
          <tr><th>Редкость</th><td>${rarity(f.rarity)}</td></tr>
          <tr><th>Вес</th><td>${f.mass[0]}–${f.mass[1]} кг</td></tr>
          <tr><th>Длина</th><td>${f.length} м</td></tr>
          <tr><th>Глубина</th><td>${depth}</td></tr>
          <tr><th>Назначение</th><td>${esc(f.purpose)}</td></tr>
          <tr><th>ID в игре</th><td><code>${esc(f.id)}</code></td></tr>
        </table>
      </aside>
      <p class="lead">Как поймать: ${esc(f.how)}.</p>
      <h2>Жареная</h2>
      <p class="cooked">${fishIcon("cooked_" + f.id)} <b>${esc(f.cooked)}</b> — сытность ${f.hunger}. Жарится в печи или на костре.</p>
    </div>`;
}

function notFound() {
  return `<h1>Страница не найдена</h1><p><a href="#/">На главную</a></p>`;
}

// ---------- переходы ----------

function render() {
  const parts = location.hash.replace(/^#\/?/, "").split("/");
  const [section, id] = parts;
  const page = document.getElementById("page");
  let html;
  let tab = section || "home";
  if (!section) html = home();
  else if (section === "minerals") html = minerals();
  else if (section === "mineral") (html = mineral(id)), (tab = "minerals");
  else if (section === "places") html = places();
  else if (section === "list") html = list();
  else if (section === "fish" && id) (html = fish(id)), (tab = "fish");
  else if (section === "fish") html = fishPage();
  else if (section === "place") (html = place(id)), (tab = "places");
  else html = notFound();
  page.innerHTML = html;
  document.querySelectorAll(".tabs a").forEach((a) => a.classList.toggle("on", a.dataset.tab === tab));
  const h = page.querySelector("h1");
  document.title = (h && section ? h.textContent + " — " : "") + "Dreamore Вики";
  page.querySelectorAll("[data-home]").forEach((b) =>
    b.addEventListener("click", () => {
      state.home = b.dataset.home;
      render();
    })
  );
  page.querySelectorAll("[data-filter]").forEach((b) =>
    b.addEventListener("click", () => {
      state.filter = b.dataset.filter;
      render();
    })
  );
}

function setupSearch() {
  const input = document.getElementById("search");
  const list = document.getElementById("suggest");
  let on = 0;
  const show = () => {
    const q = input.value.trim().toLowerCase();
    if (!q) return (list.hidden = true);
    const hits = state.data.minerals.filter((m) => m.name.toLowerCase().includes(q) || m.id.includes(q)).slice(0, 10);
    on = 0;
    list.innerHTML = hits.length
      ? hits.map((m, i) => `<li><a href="#/mineral/${m.id}" class="${i === 0 ? "on" : ""}">${icon(m.id)}${esc(m.name)}</a></li>`).join("")
      : '<li class="muted" style="padding:6px 8px">Ничего не нашлось</li>';
    list.hidden = false;
  };
  input.addEventListener("input", show);
  input.addEventListener("focus", show);
  input.addEventListener("keydown", (e) => {
    const links = [...list.querySelectorAll("a")];
    if (!links.length) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      links[on].classList.remove("on");
      on = (on + (e.key === "ArrowDown" ? 1 : links.length - 1)) % links.length;
      links[on].classList.add("on");
    } else if (e.key === "Enter") {
      location.hash = links[on].getAttribute("href");
      list.hidden = true;
      input.blur();
    } else if (e.key === "Escape") list.hidden = true;
  });
  document.addEventListener("click", (e) => {
    if (!e.target.closest(".search")) list.hidden = true;
  });
  list.addEventListener("click", () => {
    list.hidden = true;
    input.value = "";
  });
}

window.addEventListener("hashchange", () => {
  render();
  window.scrollTo(0, 0);
});

load()
  .then(() => {
    render();
    setupSearch();
  })
  .catch((e) => {
    document.getElementById("page").innerHTML = `<h1>Не удалось загрузить данные</h1>
      <p>Сайт надо открывать через <code>scripts\\wiki.ps1</code>, а не двойным щелчком по файлу.</p><p class="muted">${esc(e)}</p>`;
  });
