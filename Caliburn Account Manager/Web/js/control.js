'use strict'
// Account control: open windows, joining the same server, relaunching and the watcher
const controlTabs = [['Windows', 'Windows', 'shrink'], ['Sync', 'Server sync', 'users'], ['Relaunch', 'Relaunch', 'refresh'], ['Watcher', 'Watcher', 'eye']]
const control = {tab: 'Windows', status: '', relaunch: '', live: null}

function openControl(tab = control.tab) {
  control.tab = tab
  openSheet('control', 'Account control', '<i class="dot live"></i><span id="controlCount"></span>', `<div class="sheetBody">${seg('controlTab', controlTabs, tab, 'subtabs sheetTabs')}<div class="sheetPane" id="controlPane"></div></div>`)
  drawControl()
}

function drawControl(swap = '') {
  const box = $('#controlPane')
  if (!box) return
  const top = box.scrollTop
  box.className = 'sheetPane ' + swap
  box.innerHTML = {Windows: windowsTab, Sync: syncTab, Relaunch: relaunchTab, Watcher: watcherTab}[control.tab]()
  if (!swap) box.scrollTop = top
  drawControlCount()
  paintSliders(box)
}

const drawControlCount = () => { const box = $('#controlCount'); if (box) box.textContent = state.accounts.filter(a => a.state === 'running').length + ' running' }

onAccounts.push(() => {
  if (!sheetIs('control')) return
  drawControlCount()
  if (control.tab === 'Windows' && !$('#controlPane').contains(document.activeElement?.closest('input'))) drawControl()
})

const windowsTab = () => {
  const running = state.accounts.filter(a => a.state === 'running')
  return `<div class="lineBar"><h2 class="flex">Open windows</h2>${btn('minimizeAll', 'Minimize all', 'minus')}${btn('closeAll', 'Close all', 'stop', 'white')}</div>
    <div class="table" style="flex:none;max-height:260px;min-height:92px">${running.map(a => `<div class="listitem" style="padding:7px 12px"><span class="avatar">${face(a)}</span><span class="flex"><strong class="cut">${esc(nameOf(a))}</strong><small class="cut">${esc(a.presence?.text || '@' + shown(a))}</small></span>${ic('showWindow', 'maximize', 'Show', a.id)}${ic('minimizeWindow', 'minus', 'Minimize', a.id)}${ic('closeWindow', 'x', 'Close', a.id)}</div>`).join('') || `<div class="blank">${icon('shrink')}Roblox is not running</div>`}</div>
    <div class="panel">${toggleRow('AccountControl', 'AutoMinimize', 'Keep windows minimized')}${toggleRow('AccountControl', 'AutoCloseExcess', 'Close the newest windows over the limit')}${numberRow('AccountControl', 'MaximumInstances', 'Window limit', 0, 100, 1, '0 = off')}${toggleRow('AccountControl', 'StartOnLaunch', 'Open this when the app starts')}</div>`
}

const syncTargets = () => new Set(setting('AccountControl', 'SyncTargets').split(',').filter(Boolean))
const targetList = () => {
  const picked = syncTargets()
  return `<div class="lineBar"><h3 class="flex">Accounts <span class="badge">${state.accounts.filter(a => picked.has(a.id)).length}</span></h3>${btn('targetsChecked', 'Use selected', 'check', 'miniBtn')}${btn('targetsAll', 'All', '', 'miniBtn')}${btn('targetsNone', 'None', '', 'miniBtn')}</div>
    <div class="targets">${state.accounts.map(a => `<button type="button" class="target ${picked.has(a.id) ? 'on' : ''}" data-do="target" data-id="${a.id}" role="checkbox" aria-checked="${picked.has(a.id)}"><span class="check ${picked.has(a.id) ? 'checked' : ''}">${picked.has(a.id) ? icon('check') : ''}</span><span class="avatar">${face(a)}</span><span class="cut">${esc(nameOf(a))}</span></button>`).join('')}</div>`
}

const syncTab = () => {
  const source = account(setting('AccountControl', 'SyncSource'))
  return `<div class="panel"><div class="setting"><span>Main account<small>Everyone else joins its server</small></span><div style="width:260px">${dd('source', source ? nameOf(source) : 'Pick an account', 'user').replace('class="dd"', 'class="dd" style="width:260px"')}</div></div>${toggleRow('AccountControl', 'PersistenceFollow', 'Follow when it changes servers')}</div>
    <div class="panel">${targetList()}</div>
    <div class="lineBar"><span class="flex note1" id="syncStatus">${esc(control.status)}</span>${btn('syncNow', 'Join its server', 'play', 'pink')}</div>`
}

const relaunchTab = () => `<div class="panel">${toggleRow('AccountControl', 'AutoRelaunch', 'Start accounts again when they leave')}${textRow('AccountControl', 'RelaunchPlaceId', 'Place ID', 'Place ID or link')}<div class="setting"><span>Job ID or private server</span>${dd('relaunchServer', serverLabel(setting('AccountControl', 'RelaunchJobId')) || 'Optional', 'lock')}</div>${numberRow('AccountControl', 'RelaunchDelay', 'Wait between tries', 10, 3600, 5, 'sec')}</div>
  <div class="panel">${targetList()}</div><div class="lineBar"><span class="flex note1" id="relaunchStatus">${esc(control.relaunch)}</span></div>`

const watcherTab = () => `<div class="panel">${toggleRow('Watcher', 'Enabled', 'Watch Roblox windows')}${toggleRow('Watcher', 'IgnoreExistingProcesses', 'Leave windows alone that were already open')}${toggleRow('Watcher', 'SaveWindowPositions', 'Remember window positions')}</div>
  <div class="panels"><div class="panel"><h3>${icon('x')}Close a window when</h3>${toggleRow('Watcher', 'ExitOnBeta', 'It is back in the home menu')}${toggleRow('Watcher', 'VerifyDataModel', 'Ignore teleports')}${toggleRow('Watcher', 'ExitIfNoConnection', 'It is not connected')}${numberRow('Watcher', 'NoConnectionTimeout', 'After', 1, 100000, 5, 'sec')}</div>
  <div class="panel"><h3>${icon('x')}Or when</h3>${toggleRow('Watcher', 'CloseRbxMemory', 'It uses too little memory')}${numberRow('Watcher', 'MemoryLowValue', 'Less than', 1, 100000, 50, 'MB')}${toggleRow('Watcher', 'CloseRbxWindowTitle', 'Its title is different')}${textRow('Watcher', 'ExpectedWindowTitle', 'Expected title')}</div></div>
  <div class="panel">${numberRow('Watcher', 'ScanInterval', 'Check windows every', 1, 3600, 1, 'sec')}${numberRow('Watcher', 'ReadInterval', 'Read logs every', 50, 60000, 50, 'ms')}<div class="setting"><span>Roblox logs</span>${btn('openLogs', 'Open', 'folder')}</div><div class="setting"><span>Handle by Sysinternals<small>Finds logs that can't be matched by time</small></span>${btn('handleTerms', 'Terms', 'note')}</div></div>`

menus.source = () => ({
  value: setting('AccountControl', 'SyncSource'), search: true,
  options: state.accounts.map(a => ({label: nameOf(a), note: control.live?.some(l => l.id === a.id) ? 'In a server now' : a.presence?.type === 2 ? a.presence.text || 'In game' : '', icon: 'user', image: state.faces[a.id], value: a.id})),
  pick: id => { setSetting('AccountControl', 'SyncSource', id); drawControl() }
})

menus.relaunchServer = () => ({
  ...serverMenu(setting('AccountControl', 'RelaunchJobId'), {any: true}),
  pick: (value, item) => {
    setSetting('AccountControl', 'RelaunchJobId', item.server ?? value)
    const place = item.place ?? placeIn(value)
    if (place) setSetting('AccountControl', 'RelaunchPlaceId', place)
    drawControl()
  }
})

function setTargets(ids) {
  setSetting('AccountControl', 'SyncTargets', [...ids].join(','))
  drawControl()
}

on('control', ({status, relaunch}) => {
  if (status != null) control.status = status
  if (relaunch != null) control.relaunch = relaunch
  if ($('#syncStatus')) $('#syncStatus').textContent = control.status
  if ($('#relaunchStatus')) $('#relaunchStatus').textContent = control.relaunch
})
