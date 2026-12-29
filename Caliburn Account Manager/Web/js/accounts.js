'use strict'
// The account list
const search = $('#query'), list = $('#rows')
const searchText = () => search.value.trim().toLowerCase()

const statusText = a => a.launching === 'waiting' ? 'Queued' : a.launching ? 'Starting' : {running: 'Running', expired: 'Expired'}[a.state] ?? 'Idle'

function statusBadge(a, small = false) {
  const text = statusText(a), kind = text.toLowerCase()
  const tip = a.state === 'unknown' ? 'Login not checked yet' : a.state === 'expired' ? 'Log in again to use this account' : a.presence?.text || text
  const mark = a.state === 'expired' ? icon('alert') : kind === 'starting' ? icon('refresh') : `<i class="dot ${kind === 'running' ? 'live' : ''}"></i>`
  return `<span class="state ${kind} ${a.state === 'unknown' ? 'unknown' : ''}" title="${esc(tip)}">${mark}<span>${text}${small ? `<small>${esc(ago(a.used))}</small>` : ''}</span></span>`
}

/** Where the search text was found: the account itself, one of its games or one of the slots. */
function match(a) {
  const text = searchText()
  const has = (...values) => values.join(' ').toLowerCase().includes(text)
  if (!text || has(a.alias, isOn('General', 'HideUsernames') ? '' : a.user, a.desc, groupLabel(a.group), statusText(a), a.presence?.text ?? '')) return {label: a.desc}
  for (const game of state.games[a.id] ?? []) {
    if (has(game.name, game.note, game.place)) return {label: game.name + ' · ' + (game.note || game.place || ''), game: game.id}
    const slot = game.slots.find(s => has(s.name, s.note))
    if (slot) return {label: game.name + ' › ' + slot.name, game: game.id, slot: slot.id}
  }
}

const sorts = {
  manual: ['Your order', 'list'], name: ['Name', 'sort'], running: ['Running first', 'play'], favorites: ['Favorites first', 'star'], expired: ['Expired first', 'alert'], used: ['Last used', 'clock']
}
const sortBy = () => sorts[setting('General', 'Sort')] ? setting('General', 'Sort') : 'manual'
const grouped = () => isOn('General', 'ShowGroups') && !state.group && sortBy() === 'manual'

function visible() {
  const found = state.accounts.filter(a => (!state.group || a.group === state.group) && (!state.stars || a.fav) && match(a))
  const by = key => found.sort((a, b) => Number(key(b)) - Number(key(a)))
  const sort = sortBy()
  if (sort === 'name') found.sort((a, b) => nameOf(a).localeCompare(nameOf(b), 'en', {numeric: true}))
  if (sort === 'running') by(a => a.state === 'running')
  if (sort === 'favorites') by(a => a.fav)
  if (sort === 'expired') by(a => a.expired)
  if (sort === 'used') by(a => a.used)
  if (grouped()) {
    const order = groupNames()
    found.sort((a, b) => order.indexOf(a.group) - order.indexOf(b.group))
  }
  return found
}

function rowHtml(a, fresh = false) {
  const m = match(a) ?? {label: a.desc}
  const color = a.aging < 0 || isOn('General', 'DisableAgingAlert') ? '' : `rgb(${255 - 5 * a.aging | 0},${204 - 178 * a.aging | 0},${77 - 64 * a.aging | 0})`
  const presence = isOn('General', 'ShowPresence') && a.presence?.type ? `<i class="here p${a.presence.type}" title="${esc(a.presence.text || ['', 'Online', 'In game', 'In Studio'][a.presence.type])}"></i>` : ''
  return `<div class="account ${a.id === state.active ? 'active' : ''} ${fresh ? 'new' : ''}" data-row="${a.id}">${checkbox(state.checked.has(a.id), a.id, 'check', 'Select ' + shown(a))}<span class="avatar">${face(a)}${presence}</span>` +
    act('select', `<span class="cut">${esc(nameOf(a))}${color ? `<i class="aging" style="background:${color}" title="Not used for more than 20 days"></i>` : ''}</span><small class="cut">@${esc(shown(a))}</small>`, 'name', a.id) +
    `<span class="desc cut ${m.game ? 'accent' : ''}" title="${esc(m.label)}">${esc(m.label || '—')}</span>${statusBadge(a, true)}${a.state === 'running' ? act('closeWindow', icon('x'), 'rowClose', a.id, 'Close Roblox') : ''}${act('favorite', icon('star', a.fav), 'fav ' + (a.fav ? 'on' : ''), a.id, a.fav ? 'Remove favorite' : 'Favorite')}</div>`
}

function drawHeader() {
  const running = state.accounts.filter(a => a.state === 'running').length, night = document.body.classList.contains('night')
  $('#summary').innerHTML = `<span><i class="dot ${running ? 'live' : ''}"></i>${running} running</span><span>${icon('users')}${plural(state.accounts.length, 'account')}</span>` + multiBadge()
  $('#window').innerHTML = ic('theme', night ? 'sun' : 'moon', night ? 'Sakura theme' : 'Midnight theme') + ic('settings', 'gear', 'Settings') + ic('pill', 'shrink', 'Small window') + ic('minimize', 'minus', 'Minimize') + ic('exit', 'x', 'Close')
  $('#pill').innerHTML = `<img src="assets/Chibi.png" alt=""><i class="dot ${running ? 'live' : ''}"></i>${running} running<span class="chevron">${icon('plus')}</span>`
  $('#groups').innerHTML = dd('groups', state.group ? groupLabel(state.group) : 'All groups', 'folder')
  $('#foot').innerHTML = act('manageGroups', icon('folder') + 'Manage groups') + act('help', icon('help') + 'Shortcuts')
}

function drawFooter(problem = '') {
  $('#local').innerHTML = problem ? icon('alert') + esc(problem) : icon('lock') + 'Saved on this PC'
}

function drawRows(newId = '') {
  const found = visible(), top = list.scrollTop, hide = isOn('General', 'HideUsernames')

  $('#listbar').innerHTML = icon('users') + `<h2>Accounts</h2><span class="badge">${found.length}</span><div class="rule"></div>` + scopeBox() +
    ic('stars', 'star', 'Favorites only', '', state.stars ? 'on' : '', state.stars) + ic('hideNames', hide ? 'hidden' : 'eye', hide ? 'Show usernames' : 'Hide usernames', '', hide ? 'on eye' : '') +
    `<button class="sort" data-menu="sort" aria-expanded="false">${icon('sort')}<span class="cut">${sortBy() === 'manual' ? 'Sort' : sorts[sortBy()][0]}</span></button>` + ic('listMenu', 'dots', 'More')

  $('#tablehead').innerHTML = checkbox(!!found.length && found.every(a => state.checked.has(a.id)), '', 'checkAll', 'Select all') + '<span></span><span>Account</span><span>Description</span><span>Status</span><span></span>'

  let html = ''
  if (grouped()) {
    for (const group of new Set(found.map(a => a.group))) {
      const inside = found.filter(a => a.group === group), closed = state.closed.has(group) && !searchText()
      html += `<button class="group ${closed ? 'closed' : ''}" data-do="foldGroup" data-id="${esc(group)}" data-group="${esc(group)}"><span class="chevron">${icon('down')}</span>${esc(groupLabel(group))}<small>${inside.length}</small><span class="rule"></span></button>`
      if (!closed) html += inside.map(a => rowHtml(a, a.id === newId)).join('')
    }
  } else html = found.map(a => rowHtml(a, a.id === newId)).join('')

  list.innerHTML = html || emptyList()
  list.scrollTop = top
  drawRange(found)
}

function emptyList() {
  if (state.accounts.length) return `<div class="blank">No accounts found${btn('clearSearch', 'Clear search')}</div>`
  return `<div class="blank"><img src="assets/Chibi-Clear.png" alt="">No accounts yet<div class="row">${btn('addAccount', 'Add account', 'plus', 'pink')}${btn('import', 'Import from another manager', 'drop')}</div></div>`
}

/** Shown only while something keeps Multi Roblox from working. */
const multiBadge = () => ['roblox', 'other'].includes(state.multi?.blocker) ? `<button type="button" class="multiOff" data-do="fixMulti">${icon('alert')}Multi Roblox is off</button>` : ''
const multiNote = () => ({roblox: 'Waits until Roblox is closed', other: 'Another program is blocking it', manager: 'Kept on by the old account manager'})[state.multi?.blocker] ?? 'Several accounts at the same time'

on('multi', multi => {
  state.multi = multi
  drawHeader()
  const note = $('[data-toggle="General.EnableMultiRbx"]')?.closest('.setting').querySelector('small')
  if (note) note.textContent = multiNote()
})

function drawRange(found = visible()) {
  const n = state.checked.size, queue = state.queue
  $('#range').innerHTML = queue
    ? `<div class="queue"><strong class="accent">${queue.done + 1} / ${queue.total}</strong><span class="cut">${esc(isOn('General', 'HideUsernames') ? '' : queue.user)}</span><div class="meter"><i style="width:${queue.done / queue.total * 100}%"></i></div></div>` + btn('cancelLaunch', 'Stop', 'stop')
    : n ? `<strong class="accent">${n} selected</strong>${ic('clearChecked', 'x', 'Clear selection')}<div class="flex"></div>${state.accounts.some(a => state.checked.has(a.id) && a.state === 'running') ? btn('closeRoblox', 'Close', 'stop') : ''}${btn('checkedMenu', 'Actions', 'dots')}${btn('move', 'Move to', 'move')}${btn('join', 'Join', 'play', 'pink')}`
    : `<span class="flex">Showing ${found.length} of ${state.accounts.length}</span>${btn('closeAll', 'Close all Roblox', 'stop')}${btn('move', 'Move to', 'move')}${btn('editAccount', 'Edit', 'edit')}`
}

/** Redraws single rows, so a status change does not touch the rest. */
function drawChanged(changed) {
  const sort = sortBy()
  if (sort !== 'manual' && sort !== 'name') return flip(list, '.account', () => drawRows())
  for (const a of changed) {
    const row = $(`[data-row="${a.id}"]`, list)
    if (row) row.outerHTML = rowHtml(a)
  }
}

function drawAll(newId) {
  drawHeader()
  drawRows(newId)
  inspect()
  drawFooter()
}

function openAccount(id) {
  if (id === state.active) return
  const before = state.accounts.findIndex(a => a.id === state.active), now = state.accounts.findIndex(a => a.id === id)
  $(`[data-row="${state.active}"]`, list)?.classList.remove('active')
  state.active = id
  $(`[data-row="${id}"]`, list)?.classList.add('active')
  localStorage.active = id
  fillPlace(account())
  inspect(now > before ? 'swapR' : 'swapL')
}

/** A click on a row. When the search found a game or slot, that opens too. */
function chooseAccount(id) {
  const m = match(account(id))
  play('press')
  openAccount(id)
  if (m?.game) {
    selectGame(id, m.game)
    openLibrary()
    if (m.slot) editSlot(m.slot)
  }
}

function check(id, range = false) {
  const rows = visible().map(a => a.id), last = rows.indexOf(state.lastChecked), now = rows.indexOf(id)
  if (range && last >= 0) for (const other of rows.slice(Math.min(last, now), Math.max(last, now) + 1)) state.checked.add(other)
  else state.checked.has(id) ? state.checked.delete(id) : state.checked.add(id)
  state.lastChecked = id
  play('switch', state.checked.has(id) ? 1.12 : .88)
  drawRows()
  drawLaunchButtons()
}

menus.groups = () => {
  const names = groupNames()
  return {
    value: state.group,
    options: [{label: 'All groups', icon: 'folder', value: '', count: state.accounts.length}, ...names.map(name => ({label: groupLabel(name), icon: 'folder', value: name, count: state.accounts.filter(a => a.group === name).length})), '-', {label: 'Manage groups', icon: 'settings', run: manageGroups}],
    pick: value => { state.group = value; list.scrollTop = 0; drawHeader(); drawRows() }
  }
}

menus.sort = () => ({
  value: sortBy(), width: 210, search: false,
  options: [...Object.entries(sorts).map(([value, [label, name]]) => ({label, icon: name, value})), '-', {label: isOn('General', 'ShowGroups') ? 'Hide group headings' : 'Show group headings', icon: 'folder', run: () => { setSetting('General', 'ShowGroups', !isOn('General', 'ShowGroups')); drawRows() }}],
  pick: value => { setSetting('General', 'Sort', value); flip(list, '.account', () => drawRows()) }
})

const listMenu = () => [
  {label: 'Check all logins', icon: 'pulse', run: () => checkLogins(state.accounts)},
  {label: 'Refresh online status', icon: 'refresh', run: async () => { await call('accounts.presence'); toast('ok', 'Online status refreshed') }},
  {label: 'Sort list by name', icon: 'sort', run: async () => {
    if (await confirmBox({title: 'Sort by name', text: 'Your own order will be replaced.', yes: 'Sort'})) { await call('accounts.sort'); setSetting('General', 'Sort', 'manual') }
  }},
  '-',
  {label: 'Select all', icon: 'check', run: () => { visible().forEach(a => state.checked.add(a.id)); drawRows(); drawLaunchButtons() }},
  {label: 'Clear saved games', icon: 'bookmark', run: clearSavedGames},
  {label: 'Import from another manager', icon: 'drop', run: () => importAccounts()}
]

async function checkLogins(accounts) {
  await call('accounts.check', {ids: accounts.map(a => a.id)})
  const expired = accounts.filter(a => account(a.id)?.expired).length
  toast(expired ? 'warn' : 'ok', expired ? plural(expired, 'account') + ' expired' : accounts.length === 1 ? 'The login works' : 'All logins work')
}

// Dragging rows into another place or group

let drag = null

list.addEventListener('pointerdown', event => {
  const row = event.target.closest('.account')
  if (!row || event.button || event.target.closest('.check,.fav') || sortBy() !== 'manual') return
  drag = {id: row.dataset.row, x: event.clientX, y: event.clientY, on: false}
})

addEventListener('pointermove', event => {
  if (!drag) return
  if (!drag.on) {
    if (Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 7) return
    drag.on = true
    drag.ids = state.checked.has(drag.id) ? visible().filter(a => state.checked.has(a.id)).map(a => a.id) : [drag.id]
    drag.ids.forEach(id => $(`[data-row="${id}"]`, list)?.classList.add('dragging'))
    drag.ghost = Object.assign(document.createElement('div'), {id: 'ghost', textContent: drag.ids.length > 1 ? plural(drag.ids.length, 'account') : nameOf(account(drag.id))})
    drag.line = Object.assign(document.createElement('div'), {id: 'insert'})
    document.body.append(drag.ghost)
    $('#accounts').append(drag.line)
    play('pop', 1.1)
  }

  drag.ghost.style.left = event.clientX + 12 + 'px'
  drag.ghost.style.top = event.clientY + 6 + 'px'

  const box = list.getBoundingClientRect()
  if (event.clientY < box.top + 36) list.scrollTop -= 9
  if (event.clientY > box.bottom - 36) list.scrollTop += 9

  $$('.group.over', list).forEach(g => g.classList.remove('over'))
  const over = document.elementFromPoint(event.clientX, event.clientY)
  const heading = over?.closest?.('.group'), row = over?.closest?.('.account')
  drag.group = heading?.dataset.group ?? null
  drag.target = null
  drag.line.hidden = true
  heading?.classList.add('over')

  if (row && !drag.ids.includes(row.dataset.row)) {
    const r = row.getBoundingClientRect()
    drag.target = row.dataset.row
    drag.after = event.clientY > r.top + r.height / 2
    drag.line.hidden = false
    drag.line.style.top = (drag.after ? r.bottom : r.top) - $('#accounts').getBoundingClientRect().top - 2 + 'px'
  }
})

addEventListener('pointerup', () => {
  const done = drag
  drag = null
  if (!done?.on) return
  done.ghost.remove()
  done.line.remove()
  $$('.group.over', list).forEach(g => g.classList.remove('over'))
  list.addEventListener('click', stopClick, {capture: true, once: true})
  setTimeout(() => list.removeEventListener('click', stopClick, true), 50)
  if (!done.target && done.group == null) return drawRows()
  play('switch', 1)
  run(() => call('accounts.move', {ids: done.ids, target: done.target, after: !!done.after, group: done.group ?? (grouped() ? account(done.target).group : null)}))
})

const stopClick = event => { event.stopPropagation(); event.preventDefault() }

// News from the app

on('accounts', ({all, changed}) => {
  if (all) {
    const known = new Set(state.accounts.map(a => a.id))
    const added = known.size ? all.find(a => !known.has(a.id))?.id : ''
    state.accounts = all
    state.checked = new Set([...state.checked].filter(id => account(id)))
    if (!account()) state.active = added || visible()[0]?.id || all[0]?.id || ''
    if (state.group && !groupNames().includes(state.group)) state.group = ''
    if ($('#shell').hidden) return
    drawHeader()
    flip(list, '.account', () => drawRows(added))
    inspect()
  } else {
    const real = changed.filter(a => account(a.id))
    for (const a of real) state.accounts[state.accounts.findIndex(b => b.id === a.id)] = a
    if ($('#shell').hidden) return
    drawHeader()
    drawChanged(real)
    if (real.some(a => a.id === state.active)) refreshInspector()
  }
  onAccounts.forEach(work => work())
})
const onAccounts = []

on('faces', faces => {
  Object.assign(state.faces, faces)
  if ($('#shell').hidden) return
  drawRows()
  const picture = $('#inspector .face')
  if (picture && account()) picture.innerHTML = face(account())
})

on('launch', data => {
  state.queue = data.finished ? null : data
  drawRange()
  drawLaunchButtons()
})
