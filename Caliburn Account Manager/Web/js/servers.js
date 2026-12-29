'use strict'
// Servers, game search, favorites, recent games and universes
const sheetTabs = [['Servers', 'Servers', 'globe'], ['Games', 'Find games', 'search'], ['Favorites', 'Favorites', 'star'], ['Recent', 'Recent', 'clock'], ['Universe', 'Universe', 'box']]
const servers = {tab: 'Servers', place: '', main: '', rows: [], order: 'playing', down: false, busy: '', found: '', search: '', games: null, term: '', next: null, universe: '', inside: null, saved: 'games', savedFind: ''}

function openServers(tab = 'Servers') {
  servers.tab = tab
  if (!servers.place || placeIn(state.place) && placeIn(state.place) !== servers.main) servers.place = servers.main = placeIn(state.place)
  openSheet('servers', 'Servers & games', `${icon('game')}<span class="cut" id="serverGame"></span>`, `<div class="sheetBody">${seg('serverTab', sheetTabs, tab, 'subtabs sheetTabs')}<div class="sheetPane" id="serverPane"></div></div>`, closeServers)
  drawServers()
  if (tab === 'Servers' && servers.place && !servers.rows.length) loadServers()
  if (tab === 'Games' && !servers.games) findGames()
  if (tab === 'Favorites' && servers.saved === 'servers') run(() => checkServers())
}

function closeServers() {
  if (servers.busy) call('servers.stop')
  closeSheet()
}

function drawServers(swap = '') {
  const box = $('#serverPane')
  if (!box) return
  // News while someone types in the search only touch the rows below it.
  if (!swap && servers.tab === 'Favorites' && document.activeElement?.id === 'savedFind') { $('#savedRows').innerHTML = savedRows(privateFavorites()); return }
  const top = box.scrollTop
  $('#serverGame').textContent = gameName(servers.place) || (servers.place ? 'Place ' + servers.place : 'No game')
  box.className = 'sheetPane ' + swap
  box.innerHTML = {Servers: serversTab, Games: gamesTab, Favorites: favoritesTab, Recent: recentTab, Universe: universeTab}[servers.tab]()
  slidePills(box, true)
  if (servers.tab === 'Servers') bindServers()
  const find = $('#savedFind')
  if (find) find.oninput = () => { servers.savedFind = find.value; $('#savedRows').innerHTML = savedRows(privateFavorites()) }
  const term = $('#gameTerm'), universe = $('#universePlace')
  if (term) term.onkeydown = event => { if (event.key === 'Enter') press('findGames') }
  if (universe) universe.onkeydown = event => { if (event.key === 'Enter') press('loadUniverse') }
  if (!swap) box.scrollTop = top
}

// Servers

const serversTab = () => `<div class="lineBar"><input class="field2" id="serverPlace" value="${esc(servers.place)}" placeholder="Place ID or game link" spellcheck="false">${servers.busy ? btn('stopServers', 'Stop', 'stop', 'white') : btn('loadServers', 'Load', 'refresh', 'pink')}<label class="slotFind" style="height:38px;max-width:none">${icon('search')}<input id="serverPlayer" placeholder="Find a player" value="${esc(servers.search)}" spellcheck="false"></label>${btn('findPlayer', 'Find', 'user')}${btn('loadRegions', 'Regions', 'pin')}</div>
  <div class="lineBar"><span class="note1" id="serverStatus" role="status"></span><span class="flex"></span><div class="seg small" role="radiogroup"><i class="pill"></i>${[['playing', 'Players'], ['ping', 'Ping'], ['region', 'Region']].map(([id, label]) => `<button type="button" role="radio" data-do="serverOrder" data-id="${id}" aria-selected="${servers.order === id}">${label}</button>`).join('')}</div>${ic('serverDown', 'sort', 'Turn the order around')}</div>
  <div class="table" id="serverRows"></div>`

function bindServers() {
  const place = $('#serverPlace'), player = $('#serverPlayer')
  place.oninput = () => { servers.place = servers.main = placeIn(place.value) || place.value.trim() }
  place.onkeydown = event => { if (event.key === 'Enter') press('loadServers') }
  player.oninput = () => { servers.search = player.value.trim() }
  player.onkeydown = event => { if (event.key === 'Enter') press('findPlayer') }
  drawServerRows()
}

function sortedServers() {
  const key = {playing: s => s.playing, ping: s => s.ping || 9999, region: s => s.region || '\uffff'}[servers.order]
  const rows = [...servers.rows].sort((a, b) => { const x = key(a), y = key(b); return (x < y ? -1 : x > y ? 1 : 0) * (servers.down ? -1 : 1) })
  return rows.sort((a, b) => (b.id === servers.found) - (a.id === servers.found) || (b.type === 'Private') - (a.type === 'Private'))
}

const serverRow = s => `<div class="server ${s.id === servers.found ? 'found' : ''}" data-server="${esc(s.id)}"><div class="players"><span>${s.playing} / ${s.maxPlayers || '?'}</span><div class="meter"><i style="width:${s.maxPlayers ? s.playing / s.maxPlayers * 100 : 0}%"></i></div></div><span>${s.ping ? s.ping + ' ms' : '—'}</span><span>${s.fps || '—'}</span><span class="cut" title="${esc(s.region ?? '')}">${s.region === 'Loading' ? 'Loading…' : esc(s.region || s.name || '—')}</span><span><span class="badge">${s.type}</span></span><span class="do">${ic('copyJob', 'copy', 'Copy Job ID', s.id)}${s.type === 'Public' ? ic('oneRegion', 'pin', 'Load region', s.id) : ic('saveListed', 'star', savedServer(s.job) ? 'Rename' : 'Save server', s.id, savedServer(s.job) ? 'on' : '', !!savedServer(s.job))}${btn('joinServer', 'Join', 'play', 'pink miniBtn', s.id)}</span></div>`

let rowsShown = 80
function drawServerRows(more = false) {
  const box = $('#serverRows')
  if (!box) return
  if (!more) rowsShown = 80
  const rows = sortedServers()
  box.innerHTML = '<div class="server heads"><span>Players</span><span>Ping</span><span>FPS</span><span>Region</span><span>Type</span><span></span></div>' + (rows.slice(0, rowsShown).map(serverRow).join('') || `<div class="blank">${icon('globe')}${servers.busy ? 'Loading…' : servers.place ? 'No servers loaded' : 'Enter a Place ID'}</div>`)
  box.onscroll = () => {
    if (rowsShown < rows.length && box.scrollTop + box.clientHeight > box.scrollHeight - 200) { const top = box.scrollTop; rowsShown += 80; drawServerRows(true); box.scrollTop = top }
  }
  if (!servers.busy) serverStatus(rows.length ? plural(rows.length, 'server') + ', ' + plural(rows.reduce((sum, s) => sum + s.playing, 0), 'player') : '')
}

const serverStatus = text => { const box = $('#serverStatus'); if (box) box.textContent = text }

async function serverWork(name, work) {
  if (servers.busy) await call('servers.stop')
  servers.busy = name
  if (servers.tab === 'Servers') drawServers()
  try { return await work() }
  finally { if (servers.busy === name) { servers.busy = ''; if (servers.tab === 'Servers' && sheetIs('servers')) drawServers() } }
}

async function loadServers() {
  if (!servers.place) { $('#serverPlace')?.focus(); throw new Error('Enter a Place ID') }
  servers.rows = []
  servers.found = ''
  await serverWork('list' + Date.now(), () => call('servers.list', {place: servers.place, id: state.active}))
}

async function findPlayer() {
  if (!servers.search) { $('#serverPlayer').focus(); throw new Error('Enter a username') }
  const found = await serverWork('find' + Date.now(), () => call('servers.find', {place: servers.place, user: servers.search}))
  if (!found) return toast('info', servers.search + ' is not in a public server of this game')
  servers.rows = [found, ...servers.rows.filter(s => s.id !== found.id)]
  servers.found = found.id
  drawServerRows()
  toast('ok', servers.search + ' was found')
}

on('servers', ({place, add, update, waiting, searched}) => {
  if (add && String(place) === servers.place) {
    const known = new Set(servers.rows.map(s => s.id))
    servers.rows.push(...add.filter(s => !known.has(s.id)))
    drawServerRows()
    serverStatus('Loading… ' + plural(servers.rows.length, 'server'))
  }
  for (const s of update ?? []) {
    const old = servers.rows.find(x => x.id === s.id)
    if (old) Object.assign(old, s)
    const row = $(`[data-server="${CSS.escape(s.id)}"]`)
    if (row && old) row.outerHTML = serverRow(old)
  }
  if (waiting) serverStatus('Roblox asks to wait a moment…')
  if (searched) serverStatus('Searched ' + plural(searched, 'server'))
})

async function loadRegions(ids) {
  ids ??= sortedServers().filter(s => s.type === 'Public' && (!s.region || s.region === 'Failed')).slice(0, 16).map(s => s.id)
  if (!ids.length) throw new Error(servers.rows.length ? 'All regions are loaded' : 'Load the servers first')
  await call('servers.regions', {ids, main: servers.main})
}

async function joinPlace(place, job = '', accounts = targets()) {
  state.place = String(place)
  state.mode = !job ? 'Place' : /^VIP:|privateServerLinkCode/i.test(job) ? 'Private server' : 'Job ID'
  state.target = job
  setSetting('General', 'SavedPlaceId', state.place)
  setSetting('General', 'SavedJobId', job)
  inspect()
  await join(accounts)
}

// Games

const gameCard = (p, i, extra = '') => {
  const starred = state.places.favorites.some(f => f.placeId === p.placeId && !f.server)
  return `<div class="gameCard in" style="animation-delay:${Math.min(i, 14) * .025}s"><div class="pic">${p.icon ? `<img src="${esc(p.icon)}" alt="" loading="lazy">` : icon('game')}</div>${extra || ic('starGame', 'star', starred ? 'Remove favorite' : 'Favorite', p.placeId, 'corner ' + (starred ? 'on' : ''), starred)}<div class="info"><b class="cut" title="${esc(p.name)}">${esc(p.name)}</b><small>${p.playing != null && !p.server && servers.tab === 'Games' ? `<span>${compact(p.playing)} playing</span>${p.likes != null ? `<span>${p.likes}% like it</span>` : ''}` : p.server ? 'Private server' : p.placeId}</small></div><div class="do">${act('pickGame', icon('play', true) + 'Pick', 'btn pink', p.id ?? p.placeId)}${ic('showServers', 'globe', 'Servers', p.placeId)}</div></div>`
}

const viewSwitch = () => `<div class="seg small"><i class="pill"></i>${[['grid', 'grid'], ['list', 'list']].map(([id, name]) => `<button type="button" data-do="gameView" data-id="${id}" aria-selected="${setting('Interface', 'ServerView') === id || id === 'grid' && setting('Interface', 'ServerView') !== 'list'}" aria-label="${id}">${icon(name)}</button>`).join('')}</div>`
const cardsOf = (games, empty, extra) => games.length ? `<div class="gameCards ${setting('Interface', 'ServerView') === 'list' ? 'list' : ''}">${games.map((g, i) => gameCard(g, i, extra?.(g))).join('')}</div>` : `<div class="blank">${icon('game')}${empty}</div>`

const gamesTab = () => `<div class="lineBar"><label class="slotFind flex" style="height:38px;max-width:none">${icon('search')}<input id="gameTerm" type="search" placeholder="Search Roblox games" value="${esc(servers.term)}" spellcheck="false"></label>${btn('findGames', 'Search', 'search', 'pink')}${viewSwitch()}</div>` +
  (servers.games ? cardsOf(servers.games, 'No games found') + (servers.next ? `<div class="lineBar"><span class="flex"></span>${btn('moreGames', 'More games', 'down')}<span class="flex"></span></div>` : '') : '<div class="blank">Loading…</div>')

const favoritesTab = () => {
  const games = state.places.favorites.filter(p => !p.server), saved = privateFavorites(), inServers = servers.saved === 'servers'
  return `<div class="lineBar">${seg('favoriteTab', [['games', 'Games' + (games.length ? ' · ' + games.length : ''), 'game'], ['servers', 'Private servers' + (saved.length ? ' · ' + saved.length : ''), 'lock']], servers.saved, 'small')}<span class="flex"></span>` + (inServers
    ? `${saved.some(p => p.twin) ? btn('removeTwins', 'Remove duplicates', 'trash') : ''}${saved.length ? btn('checkServers', 'Check all', 'refresh') : ''}${btn('addServer', 'Add server', 'plus', 'pink')}</div>` + savedList(saved)
    : `${btn('addFavorite', 'Add game', 'plus', 'pink')}${viewSwitch()}</div>` + cardsOf(games, 'No favorites yet', p => ic('favoriteMenu', 'dots', 'More', p.id, 'corner')))
}
const recentTab = () => `<div class="lineBar"><span class="flex note1">${plural(state.places.recent.length, 'recent game')}</span>${viewSwitch()}</div>` + cardsOf(state.places.recent, 'No recent games', p => ic('forgetGame', 'x', 'Remove', p.placeId, 'corner'))

async function findGames(more = false) {
  const term = $('#gameTerm')?.value.trim() ?? servers.term
  servers.term = term
  if (!more) { servers.games = null; drawServers() }
  try {
    const {games, next} = await call('places.search', {term, page: more ? servers.next : ''})
    servers.games = more ? [...servers.games, ...games.filter(g => !servers.games.some(x => x.placeId === g.placeId))] : games
    servers.next = next
  } catch (error) { servers.games ??= []; showError(error) }
  if (sheetIs('servers') && servers.tab === 'Games') { drawServers(); const input = $('#gameTerm'); input.focus(); input.setSelectionRange(term.length, term.length) }
}

function findPlace(id) {
  return state.places.favorites.find(p => p.id === id) ?? [...servers.games ?? [], ...servers.inside ?? [], ...state.places.recent, ...state.places.favorites].find(p => String(p.placeId) === id)
}

function pickGame(id) {
  const p = findPlace(id)
  state.place = String(p.placeId)
  state.mode = p.server ? 'Private server' : 'Place'
  state.target = p.server ?? ''
  setSetting('General', 'SavedPlaceId', state.place)
  setSetting('General', 'SavedJobId', state.target)
  state.tab = 'Launch'
  closeServers()
  inspect()
  toast('ok', p.name, {title: 'Game picked'})
}

async function starGame(id) {
  const old = state.places.favorites.find(p => String(p.placeId) === id && !p.server)
  if (old) await call('favorites.remove', {id: old.id})
  else await call('favorites.add', {place: id})
}

function addFavorite() {
  modal({
    title: 'Add game', tag: 'Favorites', submit: 'Add', body: field('Place ID or game link', 'place', placeIn(state.place), {max: 1000}),
    onSubmit: async ({place}) => { const p = await call('favorites.add', isPrivate(place) ? {place, job: place} : {place}); toast('ok', p.name + ' was added') }
  })
}

const favoriteMenu = id => {
  const p = findPlace(id)
  return [
    {label: 'Join now', icon: 'play', run: () => { closeServers(); return joinPlace(p.placeId, p.server ?? '') }},
    {label: 'Rename', icon: 'edit', run: () => renameServer(p)},
    ...(p.server ? [{label: 'Check again', icon: 'refresh', run: () => checkServers([id], true)}, {label: 'Copy link', icon: 'link', run: () => press('copyServer', id)}] : []),
    {label: 'Copy Place ID', icon: 'copy', run: async () => { await call('copy', {text: String(p.placeId)}); toast('ok', 'Copied') }},
    {label: 'Open its page', icon: 'link', run: () => call('link.roblox', {id: p.placeId, kind: 'game'})},
    '-', {label: 'Remove', icon: 'trash', danger: true, run: async () => { if (await confirmBox({title: p.server ? 'Remove server' : 'Remove favorite', text: p.name, yes: 'Remove', danger: true})) await call('favorites.remove', {id}) }}
  ]
}

// Universes

const universeTab = () => `<div class="lineBar"><input class="field2" id="universePlace" value="${esc(servers.place)}" placeholder="Place ID or game link" spellcheck="false">${btn('loadUniverse', 'Show places', 'box', 'pink')}${viewSwitch()}</div>` +
  (servers.universe ? `<div class="lineBar"><span class="badge">Universe ${servers.universe}</span>${ic('copyUniverse', 'copy', 'Copy universe ID')}<span class="note1">${servers.inside ? plural(servers.inside.length, 'place') : 'Loading…'}</span></div>` : '') + (servers.inside ? cardsOf(servers.inside, 'No places found') : '')

async function loadUniverse() {
  const typed = $('#universePlace').value
  servers.place = placeIn(typed) || typed.trim()
  servers.main ||= servers.place
  servers.inside = null
  servers.universe = await call('places.universe', {place: typed})
  drawServers()
  servers.inside = await call('places.inside', {universe: servers.universe})
  drawServers()
}
