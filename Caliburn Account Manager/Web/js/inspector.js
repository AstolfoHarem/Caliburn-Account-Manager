'use strict'
// The panel on the right: starting the open account, its games and its tools
const pane = $('#inspector')
const modes = {'Place': 'pin', 'Job ID': 'link', 'Private server': 'lock', 'Username': 'user'}

/** Puts the game that was saved for an account into the Place ID box. */
function fillPlace(a) {
  if (!a?.savedPlace) return
  state.place = a.savedPlace
  state.target = a.savedJob
  state.mode = !a.savedJob ? 'Place' : /privateServerLinkCode|^VIP:/i.test(a.savedJob) ? 'Private server' : 'Job ID'
}

const gamesOf = id => state.games[id] ?? []
const placeIn = text => /^\s*(\d+)\s*$|\/games\/(\d+)|placeId=(\d+)/i.exec(text ?? '')?.slice(1).find(Boolean) ?? ''

function gameName(place) {
  const id = placeIn(place) || place
  return gamesOf(state.active).find(g => g.place === id)?.name ?? [...state.places.favorites, ...state.places.recent].find(p => String(p.placeId) === id && !p.server)?.name ?? privateFavorites().find(p => String(p.placeId) === id)?.game ?? ''
}

function inspect(swap = '') {
  const a = account()
  if (!a) { pane.innerHTML = `<div class="blank">${icon('user')}Pick an account</div>`; return }

  pane.innerHTML = `<div class="player ${swap && 'swap'}"><div class="face">${face(a)}</div><div class="flex"><h2 class="cut">${esc(nameOf(a))}</h2>${act('copyName', `<span class="cut">@${esc(shown(a))}</span>${icon('copy')}`, 'handle', '', 'Copy username')}</div><span class="badge cut">${esc(groupLabel(a.group))}</span>${ic('editAccount', 'edit', 'Edit account')}</div>` +
    seg('tab', [['Launch', 'Launch', 'play'], ['Games', 'Games' + (gamesOf(a.id).length ? ' · ' + gamesOf(a.id).length : ''), 'game'], ['Tools', 'Tools', 'settings']], state.tab) +
    (state.tab === 'Launch' ? launchTab(a, swap) : toolsTab(a, swap))

  slidePills(pane)
  if (state.tab === 'Launch') bindLaunch()
  else loadFacts(a)
}

/** Status changes only touch what they need to, so typing is not interrupted. */
function refreshInspector() {
  const a = account(), busy = pane.contains(document.activeElement) && document.activeElement.matches('input')
  if (!a || !busy) return inspect()
  $('#inspector h2').textContent = nameOf(a)
  drawLaunchButtons()
}

const toggleButton = (op, yes, label) => act(op, yes ? icon('spark') : '', 'toggle ' + (yes ? 'on' : ''), '', label).replace('<button', `<button role="switch" aria-checked="${yes}"`)

function launchTab(a, swap) {
  const place = state.place, saved = a.savedPlace && a.savedPlace === place && a.savedJob === (state.mode === 'Place' ? '' : state.target)
  const starred = isFavorite(place)
  const follow = state.mode === 'Username'

  return `<div class="control ${swap}" id="launchTab">
    <div class="label">Game${dd('games', gameName(place) || 'Pick a game', 'game')}</div>
    <div class="label">Join by${dd('mode', state.mode, modes[state.mode])}</div>` +
    (follow ? '' : `<div class="label">Place ID<div class="pair"><input id="place" value="${esc(place)}" placeholder="Place ID or game link" spellcheck="false" autocomplete="off">${ic('favoritePlace', 'star', starred ? 'Remove favorite' : 'Add to favorites', '', starred ? 'on' : '', starred)}${ic('savePlace', 'bookmark', saved ? 'Saved for this account' : 'Save for this account', '', saved ? 'on' : '', saved)}</div></div>`) +
    (state.mode === 'Place' ? '' : state.mode === 'Private server' ? privateBox() : `<label class="label">${follow ? 'Username' : 'Job ID'}<input id="target" value="${esc(state.target)}" placeholder="${follow ? 'Who to follow' : 'Server Job ID'}" spellcheck="false" autocomplete="off"></label>`) +
    `<div class="lines">${state.mode === 'Place' ? `<div class="line">Random server${toggleButton('shuffle', isOn('General', 'ShuffleJobId'), 'Random server')}</div>` : ''}
    <div class="line">Minimize after launch${toggleButton('minimizeAfter', isOn('Interface', 'MinimizeAfterLaunch'), 'Minimize after launch')}</div></div>
    <div class="expiredInfo">${icon('alert')}<div class="flex"><strong>Login expired</strong><small>Log in again to join</small></div>${btn('loginAgain', 'Log in', '', 'miniBtn')}</div>
    <div class="buttons" id="launchButtons"></div></div>`
}

function drawLaunchButtons() {
  const box = $('#launchButtons'), a = account()
  if (!box || !a) return
  const n = state.checked.size, running = targets().some(t => t.state === 'running')
  box.innerHTML = (state.queue ? btn('cancelLaunch', 'Stop launching', 'stop', 'pink') : btn('join', n > 1 ? `Join with ${n}` : 'Join server', 'play', 'pink')) + btn('closeRoblox', running ? 'Close Roblox' : 'Close', 'stop', 'white')
  $('[data-do=join]', box)?.toggleAttribute('disabled', !n && a.expired || !!a.launching && !n)
  $('[data-do=closeRoblox]', box).disabled = !running
  $('#launchTab').classList.toggle('stopped', a.expired && !n)
}

let rememberPlace
function bindLaunch() {
  drawLaunchButtons()
  const keep = () => {
    clearTimeout(rememberPlace)
    rememberPlace = setTimeout(() => {
      setSetting('General', 'SavedPlaceId', state.place)
      setSetting('General', state.mode === 'Username' ? 'SavedFollowUser' : 'SavedJobId', state.mode === 'Place' ? '' : state.target)
    }, 600)
  }
  const place = $('#place'), target = $('#target')
  if (place) {
    place.oninput = () => {
      state.place = place.value.trim()
      $('.dd[data-menu=games] .cut', pane).textContent = gameName(state.place) || 'Pick a game'
      paintStar($('[data-do=favoritePlace]', pane), isFavorite(state.place))
      keep()
    }
    // A private server link holds both, the game and the code.
    place.onchange = () => { if (/privateServerLinkCode|\/share/i.test(state.place)) { state.target = state.place; state.place = placeIn(state.place); state.mode = 'Private server'; inspect(); keep(); play('switch', 1.12) } }
  }
  if (target) target.oninput = () => { state.target = target.value.trim(); keep() }
  for (const input of [place, target]) if (input) input.onkeydown = event => { if (event.key === 'Enter') { input.onchange?.(); press('join') } }
}

menus.games = () => {
  const a = account(), seen = new Set()
  const options = []
  const add = (title, games) => {
    const list = games.filter(g => g.value && !seen.has(g.value) && seen.add(g.value))
    if (list.length) options.push({title}, ...list)
  }
  add(nameOf(a), gamesOf(a.id).filter(g => g.place).map(g => ({label: g.name, icon: 'game', image: g.icon, value: g.place})))
  add('Favorites', state.places.favorites.filter(p => !p.server).map(p => ({label: p.name, icon: 'star', image: p.icon, value: String(p.placeId)})))
  add('Private servers', privateFavorites().map(p => ({label: p.name, icon: 'lock', image: p.icon, value: p.id, place: String(p.placeId), server: p.server, flag: flagOf(p, true)})))
  add('Recent', state.places.recent.map(p => ({label: p.name, icon: 'clock', image: p.icon, value: String(p.placeId)})))
  return {
    options: [...options, '-', {label: 'Find games', icon: 'search', run: () => openServers('Games')}], value: placeIn(state.place), search: true, width: 260,
    pick: (value, item) => {
      state.place = item.place ?? value
      if (item.server) { state.mode = 'Private server'; state.target = item.server }
      else if (state.mode !== 'Place') { state.mode = 'Place'; state.target = '' }
      setSetting('General', 'SavedPlaceId', state.place)
      setSetting('General', 'SavedJobId', state.target)
      inspect()
    }
  }
}

menus.mode = () => ({
  value: state.mode, search: false, options: Object.entries(modes).map(([label, name]) => ({label, icon: name, value: label})),
  pick: value => {
    if (value === state.mode) return
    state.mode = value
    state.target = value === 'Username' ? setting('General', 'SavedFollowUser') : ''
    inspect()
    $('#target')?.focus()
  }
})

async function join(accounts = targets()) {
  if (state.queue) return
  if (!accounts.length) throw new Error('Pick an account first')
  const ready = accounts.filter(a => !a.expired), expired = accounts.length - ready.length
  if (!ready.length) throw new Error('Log in again first')
  const follow = state.mode === 'Username'
  if (follow && !state.target) { $('#target')?.focus(); throw new Error('Enter a username') }
  if (!follow && !state.place && !(state.mode === 'Private server' && state.target)) {
    if (!ready.every(a => a.savedPlace)) { $('#place')?.focus(); throw new Error('Enter a Place ID') }
  }

  if (ready.length > 1 && isOn('General', 'ConfirmBatch') && !await confirmBox({
    title: 'Join with ' + ready.length + ' accounts', tag: gameName(state.place) || 'Launch', yes: 'Join', html: nameList(ready) + (expired ? `<p>${plural(expired, 'expired account')} will be skipped.</p>` : '')
  })) return

  const result = await call('launch', {ids: ready.map(a => a.id), place: follow ? '' : state.place, job: ['Job ID', 'Private server'].includes(state.mode) ? state.target : '', follow: follow ? state.target : ''})
  reportLaunch(result)
  if (result.started && isOn('Interface', 'MinimizeAfterLaunch')) showPill()
}

function reportLaunch({started, failed, stopped}) {
  if (failed.length) toast('bad', failed.map(f => f.problem.includes(f.user) ? f.problem : f.user + ': ' + f.problem).slice(0, 4).join('\n'), {title: plural(failed.length, 'account') + ' did not start'})
  if (started) toast('ok', stopped ? 'Stopped. ' + plural(started, 'account') + ' started' : plural(started, 'account') + ' started')
  else if (stopped) toast('info', 'Stopped')
}

async function players(what, accounts = targets()) {
  if (what === 'close' && accounts.length > 1 && isOn('General', 'ConfirmBatch') && !await confirmBox({title: `Close ${accounts.length} windows`, html: nameList(accounts), yes: 'Close', danger: true})) return
  const count = await call('players', {ids: accounts.map(a => a.id), do: what})
  if (what !== 'show') toast('ok', `${plural(count, 'window')} ${what === 'close' ? 'closed' : 'minimized'}`)
}

// Tools

const toolList = [
  ['browser', 'Browser', 'globe'], ['quickLogin', 'Quick Log In', 'phone'], ['avatar', 'Avatar', 'shirt'], ['friends', 'Friends', 'heart'],
  ['password', 'Password', 'key'], ['email', 'Email', 'mail'], ['displayName', 'Display name', 'edit'], ['accountPin', 'Account PIN', 'lock'],
  ['signOut', 'Sign out others', 'out'], ['copyMenu', 'Copy', 'copy'], ['details', 'Details', 'list'], ['checkLogin', 'Check login', 'pulse']
]

const toolsTab = (a, swap) => `<div class="control ${swap}"><div class="facts" id="facts"></div><div class="tools2">${toolList.map(([op, label, name]) => act(op, icon(name) + `<span class="cut">${label}</span>`, 'toolTile')).join('')}${isOn('Developer', 'DevMode') ? act('fields', icon('code') + 'Fields', 'toolTile') : ''}</div></div>`

const factsOf = {}
async function loadFacts(a) {
  const draw = () => {
    const box = $('#facts'), facts = factsOf[a.id]
    if (!box || state.active !== a.id) return
    box.innerHTML = `<span class="badge">${icon('clock')}${esc(ago(a.used))}</span>` + (facts?.robux != null ? `<span class="badge">${icon('robux')}${facts.robux.toLocaleString('en')} Robux</span>` : '') + (facts?.pin ? `<span class="badge">${icon('lock')}PIN locked</span>` : '') + (a.presence?.type > 1 && a.presence.text ? `<span class="badge cut">${icon('game')}${esc(a.presence.text)}</span>` : '')
  }
  draw()
  if (a.expired || factsOf[a.id]) return
  try { factsOf[a.id] = await call('me.info', {id: a.id}); draw() } catch { /* shown as missing */ }
}

const copyKinds = () => [
  {label: 'Username', icon: 'user', what: 'username'}, {label: 'Password', icon: 'key', what: 'password'}, {label: 'User:Password', icon: 'key', what: 'combo'},
  {label: 'User ID', icon: 'code', what: 'userId'}, {label: 'Profile link', icon: 'link', what: 'profile'}, {label: 'Group', icon: 'folder', what: 'group'},
  ...(isOn('Developer', 'DevMode') ? ['-', {label: 'Security token', icon: 'lock', what: 'token', danger: true}, {label: 'Auth ticket', icon: 'lock', what: 'ticket', danger: true}, {label: 'roblox-player link', icon: 'link', what: 'playerLink', danger: true}, {label: 'App link', icon: 'link', what: 'appLink', danger: true}] : [])
].map(item => item === '-' ? item : {...item, run: () => copyOf(item.what)})

async function copyOf(what, accounts = targets()) {
  const n = await call('accounts.copy', {ids: accounts.map(a => a.id), what, place: state.place, job: state.mode === 'Job ID' || state.mode === 'Private server' ? state.target : ''})
  toast('ok', n > 1 ? n + ' copied' : 'Copied')
}

const browserKinds = () => [
  {label: 'Home page', icon: 'globe', run: () => browse({})},
  {label: 'Link', icon: 'link', run: () => browseDialog('url')},
  {label: 'Link and script', icon: 'code', run: () => browseDialog('script')},
  {label: 'Join group', icon: 'users', run: () => browseDialog('group')},
  '-',
  {label: 'Pick browser', icon: 'settings', run: () => openSettings('Browser')}
]

async function browse(values, accounts = targets()) {
  await call('browse', {ids: accounts.map(a => a.id), ...values})
}

/** Everything an account can do, for a right click or the three dots. */
function accountMenu() {
  const accounts = targets(), one = accounts.length === 1 ? accounts[0] : null, running = accounts.some(a => a.state === 'running')
  return [
    {title: one ? nameOf(one) : plural(accounts.length, 'account')},
    {label: 'Join server', icon: 'play', fill: true, run: () => join(accounts)},
    ...(running ? [{label: 'Show window', icon: 'maximize', run: () => players('show', accounts)}, {label: 'Minimize window', icon: 'minus', run: () => players('minimize', accounts)}, {label: 'Close Roblox', icon: 'stop', run: () => players('close', accounts)}] : [{label: 'Open Roblox app', icon: 'phone', run: () => call('launch.app', {ids: accounts.map(a => a.id)})}]),
    '-',
    {label: 'Copy', icon: 'copy', sub: copyKinds()},
    {label: 'Browser', icon: 'globe', sub: browserKinds()},
    {label: 'Avatar', icon: 'shirt', run: () => press('avatar')},
    {label: 'Friends', icon: 'heart', run: () => press('friends')},
    ...(one ? [{label: 'Quick Log In', icon: 'phone', run: () => press('quickLogin')}] : []),
    '-',
    ...(one ? [{label: 'Edit', icon: 'edit', run: () => press('editAccount')}] : [{label: 'Description', icon: 'note', run: () => describeMany(accounts)}]),
    {label: 'Move to group', icon: 'move', run: moveAccounts},
    {label: 'Save current game', icon: 'bookmark', run: () => savePlace(accounts)},
    {label: 'Check login', icon: 'pulse', run: () => checkLogins(accounts)},
    ...(one ? [{label: 'Log in again', icon: 'user', run: () => loginAgain(one)}] : []),
    '-',
    {label: 'Remove', icon: 'trash', danger: true, run: () => removeAccounts(accounts)}
  ]
}

async function savePlace(accounts = targets()) {
  const values = {savedPlace: state.place, savedJob: state.mode === 'Job ID' || state.mode === 'Private server' ? state.target : ''}
  if (!values.savedPlace) throw new Error('Enter a Place ID first')
  await call('accounts.edit', {ids: accounts.map(a => a.id), values})
  toast('ok', accounts.length > 1 ? `Saved for ${accounts.length} accounts` : 'Saved for ' + nameOf(accounts[0]))
}

async function clearSavedGames() {
  const count = state.accounts.filter(a => a.savedPlace || a.savedJob).length
  if (!count) return toast('info', 'No account has a saved game')
  if (!await confirmBox({title: 'Clear saved games', text: `Forget the saved game of ${plural(count, 'account')}?`, yes: 'Clear', danger: true})) return
  await call('accounts.clearSaved')
  toast('ok', 'Saved games cleared')
}

on('places', places => {
  state.places = places
  if (!$('#shell').hidden && state.tab === 'Launch') pane.contains(document.activeElement) ? paintPrivate() : inspect()
  refreshMenu()
  if (sheetIs('servers')) drawServers()
})
