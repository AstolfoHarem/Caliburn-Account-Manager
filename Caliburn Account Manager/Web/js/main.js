'use strict'
// Clicks, keys and starting up. A button names what it does with data-do.
const actions = {
  // Window
  theme: () => setTheme(document.body.classList.contains('night') ? 'sakura' : 'midnight'),
  settings: () => openSettings(),
  pill: showPill,
  minimize: () => call('window.minimize'),
  exit: leaveApp,
  help,
  closeSheet: () => layers.at(-1)?.close(),
  closeDialog,

  // List
  select: chooseAccount,
  check: (id, button, event) => check(id, event.shiftKey),
  checkAll: () => {
    const found = visible(), all = found.every(a => state.checked.has(a.id))
    found.forEach(a => all ? state.checked.delete(a.id) : state.checked.add(a.id))
    play('switch', all ? .88 : 1.12)
    drawRows()
    drawLaunchButtons()
  },
  clearChecked: () => { state.checked.clear(); drawRows(); drawLaunchButtons() },
  favorite: async id => {
    const a = account(id), fav = !a.fav
    play(fav ? 'sparkle' : 'switch', fav ? 1.2 : .88)
    a.fav = fav
    drawChanged([a])
    $(`[data-row="${id}"] .fav`)?.classList.toggle('just', fav)
    await call('accounts.edit', {ids: [id], values: {fav}})
  },
  stars: () => { state.stars = !state.stars; play('switch', state.stars ? 1.12 : .88); flip(list, '.account', () => drawRows()) },
  hideNames: () => { setSetting('General', 'HideUsernames', !isOn('General', 'HideUsernames')); play('switch'); drawRows(); inspect() },
  listMenu: (id, button, event) => pointMenu(event, listMenu()),
  checkedMenu: (id, button, event) => pointMenu(event, accountMenu()),
  foldGroup: id => { const close = !state.closed.has(id); close ? state.closed.add(id) : state.closed.delete(id); localStorage.closed = JSON.stringify([...state.closed]); play('fold', close ? .9 : 1.15); flip(list, '.account,.group', () => drawRows()) },
  clearSearch: () => { search.value = ''; state.group = ''; state.stars = false; drawHeader(); drawRows() },
  addAccount, addLogin, addCookie: () => addCookies(), addBulk, addCustom,
  import: () => importAccounts(),
  pickBrowser: () => { if (!$('#popup').hidden) closeDialog(); openSettings('Browser') },
  editAccount: () => editAccount(targets().length === 1 ? targets()[0] : account()),
  remove: () => removeAccounts(topLayer()?.id === 'popup' ? [account()] : targets()),
  move: moveAccounts,
  manageGroups, renameGroup, removeGroup,
  copyName: () => copyOf('username', [account()]),

  // Panel on the right
  tab: (id, button) => {
    if (id === 'Games') return openLibrary()
    if (id === state.tab) return
    state.tab = id
    inspect(pickSeg(button))
  },
  favoritePlace: async () => {
    const saved = state.places.favorites.find(p => String(p.placeId) === placeIn(state.place) && !p.server)
    if (saved) { play('switch', .88); await call('favorites.remove', {id: saved.id}) }
    else { const p = await call('favorites.add', {place: state.place}); play('sparkle', 1.2); toast('ok', p.name, {title: 'Favorite added'}) }
    inspect()
  },
  savePrivate: () => { const saved = savedServer(state.target); return saved ? renameServer(saved) : saveServer(state.target, state.place) },
  savePlace: async (id, button, event) => {
    if (event.shiftKey) return clearSavedGames()
    const a = account()
    if (button.classList.contains('on')) { await call('accounts.edit', {ids: [a.id], values: {savedPlace: '', savedJob: ''}}); return toast('ok', 'No longer saved') }
    await savePlace()
  },
  shuffle: (id, button) => flipToggle(button, 'General.ShuffleJobId'),
  minimizeAfter: (id, button) => flipToggle(button, 'Interface.MinimizeAfterLaunch'),
  loginAgain: () => loginAgain(account()),
  join: () => join(),
  cancelLaunch: () => call('launch.cancel'),
  closeRoblox: () => players('close'),

  // Tools
  browser: (id, button, event) => pointMenu(event, browserKinds()),
  copyMenu: (id, button, event) => pointMenu(event, copyKinds()),
  quickLogin: () => tools.quickLogin(oneAccount()),
  password: () => tools.password(oneAccount()),
  email: () => tools.email(oneAccount()),
  displayName: () => tools.displayName(oneAccount()),
  accountPin: () => tools.accountPin(oneAccount()),
  friends: () => tools.friends(),
  avatar: openAvatars,
  signOut: signOutOthers,
  details: () => call('accounts.dump', {ids: targets().map(a => a.id)}),
  checkLogin: () => checkLogins(targets()),
  fields: () => showFields(),
  friendAdd: async () => { const {sent, problem} = await call('me.friend', {ids: targets().map(a => a.id), user: typedUser()}); toast(problem ? 'warn' : 'ok', problem || plural(sent, 'friend request') + ' sent') },
  friendBlock: async () => { const user = typedUser(), blocked = await call('me.block', {id: oneAccount().id, user}); toast('ok', `${user} is ${blocked ? 'blocked' : 'no longer blocked'}`) },
  unblockAll: async () => {
    const a = oneAccount()
    if (!await confirmBox({title: 'Unblock everyone', text: `Everyone ${shown(a)} has blocked is unblocked.`, yes: 'Unblock'})) return
    const n = await call('me.unblockAll', {id: a.id})
    toast('ok', plural(n, 'user') + ' unblocked')
  },
  userPage: async () => { const user = typedUser(); if (!/^\d+$/.test(user)) throw new Error('Enter the user ID to open a profile'); await call('link.roblox', {id: user, kind: 'user'}) },

  // Game storage
  closeLibrary, closeFinder,
  closeViewer: () => closeLayer(viewer),
  newGame: () => editGame(true),
  editGame: () => editGame(false),
  useGame: () => { const {g} = place(); state.place = g.place; state.mode = 'Place'; state.target = ''; state.tab = 'Launch'; setSetting('General', 'SavedPlaceId', g.place); closeLibrary(); inspect(); toast('ok', g.name, {title: 'Game picked'}) },
  removeGame, removeSlot, copySlot,
  newSlot: () => editSlot(''),
  slot: editSlot,
  viewPhoto: id => openGallery(place().g.slots.find(s => s.id === id)),
  turnPhoto: id => turnPhoto(Number(id)),
  clearSlots: () => { slotFilter = ''; $('#slotQuery').value = ''; drawSlots() },
  hit: id => openHit(Number(id)),

  // Servers and games
  servers: () => openServers(),
  serverTab: (id, button) => { servers.tab = id; drawServers(pickSeg(button)); if (id === 'Games' && !servers.games) return findGames(); if (id === 'Servers' && servers.place && !servers.rows.length) return loadServers() },
  loadServers, findPlayer,
  stopServers: () => call('servers.stop'),
  serverOrder: (id, button) => { if (servers.order === id) servers.down = !servers.down; servers.order = id; pickSeg(button); drawServerRows() },
  serverDown: () => { servers.down = !servers.down; play('switch'); drawServerRows() },
  loadRegions: () => loadRegions(),
  oneRegion: id => loadRegions([id]),
  copyJob: async id => { await call('copy', {text: servers.rows.find(s => s.id === id).job}); toast('ok', 'Job ID copied') },
  joinServer: id => joinPlace(servers.place, servers.rows.find(s => s.id === id).job),
  findGames: () => findGames(),
  moreGames: () => findGames(true),
  gameView: (id, button) => { pickSeg(button); setSetting('Interface', 'ServerView', id); drawServers() },
  pickGame, starGame, addFavorite, loadUniverse,
  showServers: (id) => { servers.main = servers.tab === 'Universe' ? servers.main || servers.place : id; servers.place = id; servers.rows = []; servers.tab = 'Servers'; pickSeg($('#sheet [data-do=serverTab][data-id=Servers]')); drawServers('swapL'); return loadServers() },
  favoriteTab: (id, button) => { servers.saved = id; drawServers(pickSeg(button)); if (id === 'servers') return checkServers() },
  addServer: () => saveServer(''),
  saveListed: id => { const row = servers.rows.find(s => s.id === id), saved = savedServer(row.job); return saved ? renameServer(saved) : saveServer(row.job, servers.place, row.name) },
  checkServers: () => checkServers(null, true),
  removeTwins,
  useServer: id => pickGame(id),
  joinSaved: id => { const p = findPlace(id); closeServers(); return joinPlace(p.placeId, p.server) },
  renameSaved: id => renameServer(findPlace(id)),
  copyServer: async id => { await call('copy', {text: findPlace(id).server}); toast('ok', 'Link copied') },
  favoriteMenu: (id, button, event) => pointMenu(event, favoriteMenu(id)),
  forgetGame: id => call('places.forget', {place: Number(id)}),
  copyUniverse: async () => { await call('copy', {text: servers.universe}); toast('ok', 'Copied') },

  // Avatar
  loadOutfits, wearJson,
  wearOutfit: id => wear({outfit: id}),
  copyOutfit: async id => { await call('copy', {text: await call('outfits.get', {id})}); toast('ok', 'Avatar JSON copied') },
  copyAvatar: async () => { await call('copy', {text: await call('avatar.get', {id: oneAccount().id})}); toast('ok', 'Avatar JSON copied') },
  itemPage: id => call('link.roblox', {id, kind: 'item'}),
  buyItem: async (id, button) => { const [owner, item] = id.split(','); if (await call('avatar.buy', {id: owner, item})) toast('ok', 'Item added') },

  // Account control
  control: () => openControl(),
  controlTab: (id, button) => { control.tab = id; drawControl(pickSeg(button)); if (id === 'Sync') return call('control.sources').then(live => { control.live = live }) },
  minimizeAll: () => players('minimize', []),
  closeAll: async () => {
    const open = await call('players.windows')
    if (open && !await confirmBox({title: 'Close all Roblox', text: `${plural(open, 'window')} will close, also those not started here.`, yes: 'Close all', danger: true})) return
    const {windows, left, still} = await call('players.closeAll')
    if (still) return toast('bad', `${still} could not be closed`)
    if (!windows && !left) return toast('info', 'Roblox is not running')
    toast('ok', [windows && plural(windows, 'window'), left && `${left} without a window`].filter(Boolean).join(', '), {title: 'Roblox closed'})
  },
  fixMulti: () => call('multi.fix'),
  showWindow: id => players('show', [account(id)]),
  minimizeWindow: id => players('minimize', [account(id)]),
  closeWindow: id => players('close', [account(id)]),
  target: id => { const ids = syncTargets(); ids.has(id) ? ids.delete(id) : ids.add(id); play('switch', ids.has(id) ? 1.12 : .88); setTargets(ids) },
  targetsAll: () => setTargets(state.accounts.map(a => a.id)),
  targetsNone: () => setTargets([]),
  targetsChecked: () => { if (!state.checked.size) throw new Error('No accounts are selected in the list'); setTargets(state.checked) },
  syncNow: async () => reportLaunch(await call('control.join')),
  openLogs: async () => { const n = await call('watcher.logs'); if (n) toast('ok', plural(n, 'log') + ' opened') },
  handleTerms: async () => { const accepted = await call('watcher.handle', {open: true}); if (accepted) toast('ok', 'Its terms are accepted') },

  // Settings
  settingsTab: (id, button) => { settingsView.tab = id; drawSettings(pickSeg(button)) },
  setTheme: (id, button) => { pickSeg(button); setTheme(id); drawSettings() },
  editTheme,
  importTheme: async () => { state.theme = await call('theme.import'); closeDialog(); state.theme = {...state.theme}; applyTheme(); toast('ok', 'Theme loaded') },
  resetTheme: async () => { const theme = await call('theme.reset'); closeDialog(); state.theme = theme; applyTheme() },
  startup: async (id, button) => { const next = !settingsView.startup; await call('settings.startup', {on: next}); settingsView.startup = next; paintToggle(button, next) },
  openFolder: () => call('settings.folder'),
  openLog: () => call('settings.log'),
  resetPrompts: async () => { await call('settings.prompts'); toast('ok', 'All questions are asked again') },
  pickClientFile: async () => { state.settings.General.CustomClientSettings = await call('settings.clientFile'); drawSettings() },
  clearClientFile: async () => { state.settings.General.CustomClientSettings = await call('settings.clientFile', {clear: true}); drawSettings() },
  setPassword: () => setPassword(),
  dropPassword: () => setPassword(true),
  testSound: () => { play('pop'); play('ok', 1, .25); play('sparkle', 1.2, .7) },
  link: name => call('link', {name}),
  checkUpdate, installUpdate,
  findBrowsers: () => { settingsView.browsers = null; return loadBrowsers(true) },
  useBrowser: async id => {
    settingsView.browsers.current = id
    drawSettings()
    await call('browsers.pick', {id})
  },
  reinstallBrowser: id => { if (!$('#popup').hidden) closeDialog(); return call('browsers.reinstall', {id}) },
  manualBrowser: id => call('browsers.manualLink', {id}),
  stopBrowser: () => call('browsers.stop'),
  stopLogins: () => call('login.stop'),

  // Accounts that are locked or damaged
  useBackup: async () => { const door = await call('accounts.useBackup'); closeDialog(); setTimeout(openDoor, 200, door) },
  startOver: async () => { if (await confirmBox({title: 'Start empty', text: 'The unreadable file is kept as AccountData.json.bak.', yes: 'Start empty'})) openDoor(await call('accounts.startOver')); else askBackup({problem: 'The saved accounts could not be read.', backup: false}) },

  step: (id, button) => {
    const box = button.parentElement, input = $('input', box), {min, max, step} = box.dataset
    const next = Math.min(Number(max), Math.max(Number(min), (Number(input.value) || 0) + Number(id) * Number(step)))
    input.value = Number(next.toFixed(3))
    play('tick', .8 + .5 * (next - min) / (max - min))
    input.dispatchEvent(new Event('change', {bubbles: true}))
  }
}

const press = (op, id = '', button = null, event = {}) => run(() => actions[op](id, button, event))

// Toggles, sliders and text boxes that belong to a setting

function paintToggle(button, yes) {
  button.classList.toggle('on', yes)
  button.setAttribute('aria-checked', yes)
  button.innerHTML = yes ? icon('spark') : ''
  play('switch', yes ? 1.12 : .88)
}

function flipToggle(button, key) {
  const [section, name] = key.split('.'), yes = !isOn(section, name)
  setSetting(section, name, yes)
  paintToggle(button, yes)
  afterSetting(section, name)
}

function afterSetting(section, name) {
  if (name === 'Animations' || name === 'ScaleFonts' || name === 'WindowScale') applyLook()
  if (name === 'Sounds') setVolume()
  if (['HideUsernames', 'ShowPresence', 'DisableAgingAlert', 'ShowGroups'].includes(name)) { drawRows(); inspect() }
  if (name === 'DevMode' || name === 'ShuffleJobId') inspect()
}

document.addEventListener('change', event => {
  const key = event.target.dataset.set
  if (!key) {
    if (event.target.id === 'robloxVersion') run(() => call('version.set', {version: event.target.value.trim()}))
    return
  }
  const [section, name] = key.split('.'), box = event.target.closest('.stepper')
  let value = event.target.value.trim()
  if (box) {
    const number = Number(value.replace(',', '.'))
    value = String(Number.isFinite(number) && value ? Math.min(Number(box.dataset.max), Math.max(Number(box.dataset.min), number)) : setting(section, name))
    event.target.value = value
  }
  setSetting(section, name, value)
  afterSetting(section, name)
})

let lastSlide = ''
document.addEventListener('input', event => {
  const key = event.target.dataset.slide
  if (!key) return
  const {value, min, max} = event.target, [section, name] = key.split('.')
  paintSliders(event.target.parentElement.parentElement)
  if (value === lastSlide) return
  lastSlide = value
  if (name === 'Sounds') { setSetting(section, name, value); setVolume() }
  play('tick', .8 + .5 * (value - min) / (max - min))
})
document.addEventListener('change', event => {
  const key = event.target.dataset.slide
  if (!key) return
  const [section, name] = key.split('.')
  setSetting(section, name, event.target.value)
  afterSetting(section, name)
  play('press', 1.1)
})

// Mouse

document.addEventListener('click', event => {
  const target = event.target
  if (target.closest('.ddFind')) return
  const menu = target.closest('[data-menu]')
  if (menu) return openMenu(menu)
  const toggle = target.closest('[data-toggle]')
  if (toggle) return flipToggle(toggle, toggle.dataset.toggle)
  const button = target.closest('[data-do]')
  if (button) {
    if (button.disabled || button.classList.contains('busy')) return
    if (!['check', 'checkAll', 'favorite', 'foldGroup', 'theme', 'tab', 'serverTab', 'controlTab', 'settingsTab', 'step', 'target', 'select', 'hideNames', 'stars', 'closeDialog', 'closeSheet', 'exit', 'shuffle', 'minimizeAfter', 'startup'].includes(button.dataset.do)) play('press', button.matches('.pink') ? 1.06 : 1)
    if (button.matches('.pink,.white')) animate(button, 'go')
    return press(button.dataset.do, button.dataset.id, button, event)
  }
  const row = target.closest('.account')
  if (row) chooseAccount(row.dataset.row)
})

list.addEventListener('dblclick', event => { if (event.target.closest('.account') && !event.target.closest('.check,.fav')) press('join') })

document.addEventListener('contextmenu', event => {
  if (event.target.matches('input,textarea')) return
  event.preventDefault()
  const row = event.target.closest('.account')
  if (!row) return
  const id = row.dataset.row
  if (state.checked.size && !state.checked.has(id)) { state.checked.clear(); drawRows() }
  openAccount(id)
  pointMenu(event, accountMenu())
})

for (const edge of $$('.edge')) edge.addEventListener('pointerdown', event => { if (event.button === 0) call('window.grab', {edge: edge.classList[1]}) })

// The header and the pill move the window. The app moves it, because drag areas of the browser freeze it while the page is animated.
const pill = $('#pill'), banner = $('#shell>header')
let dragged = false
for (const handle of [pill, banner]) handle.addEventListener('pointerdown', event => {
  if (event.button !== 0 || handle === banner && event.target.closest('button')) return
  const from = [event.screenX, event.screenY]
  const move = now => {
    if (Math.hypot(now.screenX - from[0], now.screenY - from[1]) < 4) return
    end()
    dragged = true
    call('window.grab', {edge: 'move'}).finally(() => setTimeout(() => { dragged = false }, 80))
  }
  const end = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', end) }
  addEventListener('pointermove', move)
  addEventListener('pointerup', end)
})
banner.addEventListener('dblclick', event => { if (!event.target.closest('button')) call('window.maximize') })
pill.addEventListener('click', () => { if (!dragged) { play('press'); leavePill() } })

on('reveal', () => leavePill())
on('exit', leaveApp)
on('window', ({maximized}) => { document.body.classList.toggle('maximized', maximized); requestAnimationFrame(() => slidePills(document, true)) })

// Dropped text with cookies adds accounts
addEventListener('dragover', event => event.preventDefault())
addEventListener('drop', event => {
  event.preventDefault()
  const text = event.dataTransfer.getData('text')
  if (/_\|WARNING/.test(text)) addCookies(text)
})

// Search

search.oninput = () => {
  drawRows()
  list.scrollTop = 0
}

function focusSearch() {
  closeMenu()
  search.focus()
  search.select()
}

// Keys

addEventListener('keydown', event => {
  if (menuKey(event)) return
  const now = document.activeElement, typing = now.matches('input,textarea'), top = topLayer(), key = event.key

  if (now.matches('.dd') && ['Enter', ' ', 'ArrowDown', 'ArrowUp'].includes(key)) { event.preventDefault(); return openMenu(now) }
  if (now.matches('.dd') && key.length === 1 && !event.ctrlKey && !event.altKey) { openMenu(now); return }

  if (top) {
    if (top === finder && finderKey(event)) return
    if (top === viewer && ['ArrowLeft', 'ArrowRight'].includes(key)) return turnPhoto(key === 'ArrowRight' ? 1 : -1)
    if (event.ctrlKey && key.toLowerCase() === 'f') {
      event.preventDefault()
      const box = $('#slotQuery,#gameTerm,#serverPlayer,#outfitUser', top)
      box?.focus()
      box?.select()
    }
    if (key === 'Escape') {
      event.preventDefault()
      if (top === library && slotFilter) actions.clearSlots()
      else layers.at(-1).close()
    }
    if (key === 'Tab') trapFocus(top, event)
    return
  }

  if ($('#shell').hidden) return
  if (event.ctrlKey && key.toLowerCase() === 'f') { event.preventDefault(); return focusSearch() }
  if (now === search) {
    if (key === 'Escape') { event.preventDefault(); if (search.value) { search.value = ''; drawRows() } else search.blur() }
    if (key === 'Enter' && visible().length) { event.preventDefault(); search.blur(); chooseAccount(visible()[0].id) }
    if (key !== 'ArrowDown') return
  }
  else if (typing) return

  if (event.ctrlKey && key.toLowerCase() === 'a') { event.preventDefault(); return actions.checkAll() }
  if (key === 'ArrowDown' || key === 'ArrowUp') {
    const rows = $$('.account', list).map(r => r.dataset.row), at = rows.indexOf(state.active), next = rows[Math.min(rows.length - 1, Math.max(0, at + (key === 'ArrowDown' ? 1 : -1)))]
    if (!next) return
    event.preventDefault()
    search.blur()
    play('hover')
    openAccount(next)
    $(`[data-row="${next}"]`, list).scrollIntoView({block: 'nearest'})
  }
  if (key === 'Escape' && state.checked.size) actions.clearChecked()
  if (key === 'Delete') press('remove')
  if (key === 'F2') press('editAccount')
  if (now.closest('button,.dd')) return
  if (key === ' ' && account()) { event.preventDefault(); check(state.active) }
  if (key === 'Enter' && account()) press('join')
})

addEventListener('resize', () => slidePills(document, true))
addEventListener('unhandledrejection', event => { showError(event.reason) })
addEventListener('error', event => { if (app) call('log', {text: `${event.message} ${event.filename}:${event.lineno}`}).catch(() => {}) })

try { state.closed = new Set(JSON.parse(localStorage.closed ?? '[]')) } catch { /* starts open */ }
$$('[data-icon]').forEach(slot => { slot.outerHTML = icon(slot.dataset.icon) })
for (const cls of ['', 'second', 'third']) $('#shell>header').insertAdjacentHTML('beforeend', icon('spark', true).replace('<svg ', `<svg class="orn ${cls}" `))
// Slow movements look the same with a few steps a second, all at the same moment, and cost far less than running at the speed of the screen.
const drift = (step, ...names) => setInterval(() => {
  if (!document.hidden) for (const a of document.getAnimations()) if (names.includes(a.animationName) && a.playState === 'paused') a.currentTime += step
}, step)
drift(80, 'twinkle', 'beat')
drift(40, 'bob')
start()
