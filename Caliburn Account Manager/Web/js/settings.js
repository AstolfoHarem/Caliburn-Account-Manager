'use strict'
// Settings. A row changes its setting right away.
const settingTabs = [['General', 'General', 'gear'], ['Launch', 'Launch', 'play'], ['Browser', 'Browser', 'globe'], ['Look', 'Look', 'palette'], ['Sounds', 'Sounds', 'sound'], ['Security', 'Security', 'lock'], ['Developer', 'Developer', 'code'], ['About', 'About', 'info']]
const settingsView = {tab: 'General', browsers: null, startup: false, robloxVersion: '', update: null}

const small = text => text ? `<small>${esc(text)}</small>` : ''
const toggleRow = (section, name, label, note = '') => `<div class="setting"><span>${esc(label)}${small(note)}</span><button type="button" class="toggle ${isOn(section, name) ? 'on' : ''}" role="switch" aria-checked="${isOn(section, name)}" aria-label="${esc(label)}" data-toggle="${section}.${name}">${isOn(section, name) ? icon('spark') : ''}</button></div>`
const numberRow = (section, name, label, min, max, step = 1, unit = '') => `<div class="setting"><span>${esc(label)}</span>${unit ? `<small>${esc(unit)}</small>` : ''}${stepper(name, setting(section, name), min, max, step, `data-set="${section}.${name}" aria-label="${esc(label)}"`)}</div>`
const textRow = (section, name, label, placeholder = '', type = 'text') => `<label class="setting"><span>${esc(label)}</span><input type="${type}" data-set="${section}.${name}" value="${esc(setting(section, name))}" placeholder="${esc(placeholder)}" spellcheck="false" autocomplete="off"></label>`
const sliderRow = (section, name, label, min, max, step, show) => `<label class="setting"><span>${esc(label)}</span><input type="range" class="slider" min="${min}" max="${max}" step="${step}" value="${esc(setting(section, name))}" data-slide="${section}.${name}" data-show="${show}"><span class="value"></span></label>`
const buttonRow = (label, op, text, name = '', note = '', cls = '') => `<div class="setting"><span>${esc(label)}${small(note)}</span>${btn(op, text, name, cls)}</div>`
const panel = (...rows) => `<div class="panel">${rows.join('')}</div>`

function paintSliders(root) {
  for (const slider of $$('.slider', root)) {
    slider.style.setProperty('--at', (slider.value - slider.min) / (slider.max - slider.min) * 100 + '%')
    const box = $('.value', slider.parentElement)
    if (box) box.textContent = slider.dataset.show === 'percent' ? Math.round(slider.value * 100) + '%' : slider.dataset.show === 'volume' ? (Number(slider.value) ? slider.value + '%' : 'Off') : slider.value
  }
}

function openSettings(tab = settingsView.tab) {
  settingsView.tab = tab
  openSheet('settings', 'Settings', '', `<div class="settingsBody"><div class="sideTabs seg" role="tablist"><i class="pill"></i>${settingTabs.map(([id, label, name]) => `<button type="button" role="tab" data-do="settingsTab" data-id="${id}" aria-selected="${id === tab}">${icon(name)}${label}</button>`).join('')}</div><div class="sheetPane" id="settingsPane"></div></div>`)
  drawSettings()
}

function drawSettings(swap = '') {
  const box = $('#settingsPane')
  if (!box) return
  const top = box.scrollTop
  box.className = 'sheetPane ' + swap
  box.innerHTML = {General: generalTab, Launch: startTab, Browser: browserTab, Look: lookTab, Sounds: soundsTab, Security: securityTab, Developer: developerTab, About: aboutTab}[settingsView.tab]()
  if (!swap) box.scrollTop = top
  paintSliders(box)
  slidePills(box, true)
  if (settingsView.tab === 'Browser' && !settingsView.browsers) loadBrowsers()
  if (settingsView.tab === 'Launch' && !settingsView.robloxVersion) call('version').then(v => { settingsView.robloxVersion = v; const input = $('#robloxVersion'); if (input) input.placeholder = v }).catch(() => {})
}

const generalTab = () => panel(
  `<div class="setting"><span>Start with Windows</span>${toggleButton('startup', settingsView.startup, 'Start with Windows')}</div>`,
  toggleRow('Interface', 'AlwaysOnTop', 'Keep this window on top'),
  toggleRow('General', 'CheckForUpdates', 'Look for updates'),
  buttonRow('Settings and accounts', 'openFolder', 'Open folder', 'folder')
) + panel(
  toggleRow('General', 'ShowPresence', 'Show who is online or in a game'),
  numberRow('General', 'PresenceUpdateRate', 'Refresh every', 1, 9999, 1, 'min'),
  toggleRow('General', 'CheckSessions', 'Check logins when the app starts'),
  toggleRow('General', 'AutoCookieRefresh', 'Renew logins that were not used for 20 days'),
  toggleRow('General', 'SavePasswords', 'Save passwords when logging in'),
  toggleRow('General', 'DisableAgingAlert', 'Hide the dot on accounts not used for 20 days'),
  toggleRow('General', 'HideUsernames', 'Hide usernames'),
  toggleRow('General', 'DisableImages', 'Do not load pictures from Roblox')
) + panel(
  toggleRow('General', 'ConfirmBatch', 'Ask before actions on several accounts'),
  buttonRow('Questions with "Don\'t ask again"', 'resetPrompts', 'Ask again', 'refresh')
)

const startTab = () => panel(
  toggleRow('General', 'EnableMultiRbx', 'Multi Roblox', multiNote()),
  toggleRow('General', 'CloseTrayRoblox', 'Close Roblox when it has no window', 'In the tray, or left behind after a game'),
  toggleRow('General', 'HideRbxAlert', 'Do not warn when Roblox is already open'),
  numberRow('General', 'AccountJoinDelay', 'Wait between accounts', 0, 3600, 1, 'sec'),
  toggleRow('General', 'AsyncJoin', 'Start the next account when the window is open', 'Instead of waiting'),
  toggleRow('General', 'AutoCloseLastProcess', 'Close the old window when an account joins again'),
  numberRow('General', 'MaxRecentGames', 'Recent games to keep', 0, 100)
) + panel(
  toggleRow('General', 'ShuffleJobId', 'Join a random server'),
  toggleRow('General', 'ShuffleChoosesLowestServer', 'Pick the emptiest server'),
  numberRow('General', 'ShufflePageCount', 'Server pages to pick from', 1, 100)
) + panel(
  toggleRow('General', 'UnlockFPS', 'Change the frame rate limit'),
  numberRow('General', 'MaxFPSValue', 'Frame rate limit', 1, 9999, 10, 'FPS'),
  `<div class="setting"><span>Own ClientAppSettings.json${small(setting('General', 'CustomClientSettings') ? 'In use' : '')}</span>${setting('General', 'CustomClientSettings') ? btn('clearClientFile', 'Remove', 'x') : ''}${btn('pickClientFile', 'Pick file', 'folder')}</div>`
) + panel(
  toggleRow('General', 'UseOldJoin', 'Start RobloxPlayerBeta.exe directly', 'The old way to join'),
  toggleRow('General', 'IsTeleport', 'Join as a teleport'),
  `<label class="setting"><span>Roblox version</span><input id="robloxVersion" placeholder="${esc(settingsView.robloxVersion || 'Newest')}" spellcheck="false"></label>`,
  textRow('General', 'ServerRegionFormat', 'Region text'),
  textRow('General', 'IPApiLink', 'Region lookup')
)

// Browser

const currentBrowser = () => settingsView.browsers?.list.find(b => b.id === settingsView.browsers.current)?.name ?? 'Browser'

async function loadBrowsers(refresh = false) {
  settingsView.browsers = await call('browsers', {refresh}).catch(error => { showError(error); return {list: [], current: ''} })
  if (sheetIs('settings') && settingsView.tab === 'Browser') drawSettings()
}

const browserTab = () => {
  const {list = [], current} = settingsView.browsers ?? {}, picked = list.find(b => b.id === current)
  return `<div class="panel"><h3>${icon('globe')}<span class="flex">Browser for logging in and opening pages</span>${ic('findBrowsers', 'refresh', 'Look again')}</h3>${list.map(b => `<button type="button" class="browser press ${b.id === current ? 'on' : ''}" data-do="useBrowser" data-id="${esc(b.id)}" role="radio" aria-checked="${b.id === current}"><i class="mark"></i><span class="flex"><strong>${esc(b.name)}</strong><small>${esc(b.note)}</small></span>${['chromium', 'cefsharp'].includes(b.id) && b.ready ? act('reinstallBrowser', icon('refresh') + 'Install again', 'btn miniBtn', b.id) : ''}</button>`).join('')}<div style="height:7px"></div></div>` +
    (picked && !picked.extras ? `<div class="warnBox">${icon('info')}Stealth, extensions, proxies and NopeCHA need Chromium, Edge, Chrome or Opera.</div>` : '') +
    panel(toggleRow('General', 'Stealth', 'Stealth mode', 'Hides that the browser is controlled'), toggleRow('General', 'UseProxies', 'Use proxies', 'From proxies.txt'), numberRow('General', 'ProxyTimeout', 'Proxy timeout', 100, 120000, 500, 'ms'), numberRow('General', 'ProxyTestLimit', 'Proxies to test', 1, 1000)) +
    panel(textRow('General', 'NopechaKey', 'NopeCHA key', 'Your own key', 'password'), toggleRow('General', 'NopechaAutoSolve', 'NopeCHA clicks the answer'), buttonRow('NopeCHA', 'link', 'Website', 'link', '', '').replace('data-id=""', 'data-id="nopecha"')) +
    panel(buttonRow('Extensions, BrowserConfig.json and proxies.txt', 'openFolder', 'Open folder', 'folder', 'Put an unpacked extension into "extension"'))
}

on('browser', data => {
  const old = $('#toasts [data-toast=browser]')
  if (data.failed || data.broken) {
    old?.leave?.()
    if (!data.stopped) setTimeout(browserProblem, 250, data)
    return
  }
  if (data.done) { old?.leave?.(); toast('ok', data.name + ' is ready'); settingsView.browsers = null; return void loadBrowsers() }
  if (!old || old.classList.contains('leaving')) toast('info', '', {title: 'Downloading ' + data.name, time: 0, id: 'browser', html: `<div class="meter"><i style="width:0"></i></div>${btn('stopBrowser', 'Stop', 'x')}`})
  $('#toasts [data-toast=browser] .meter i').style.width = data.share * 100 + '%'
})

async function browserProblem({id, name, broken}) {
  const own = ['chromium', 'cefsharp'].includes(id), manual = own ? await call('browsers.manual', {id}) : null
  modal({
    title: broken ? name + ' did not open' : name + ' did not download', tag: 'Browser', cancel: 'Close',
    body: own ? `<p>Try again, pick another browser, or install it yourself: download it, open the zip and copy what is in <strong>${esc(manual.inside)}</strong> into this folder.</p><div class="listitem">${icon('folder')}<span class="flex copyable" style="overflow-wrap:anywhere">${esc(manual.folder)}</span></div>` : '<p>Close its other windows and try again, or pick another browser.</p>',
    extra: own ? act('manualBrowser', icon('drop') + 'Download', 'btn', id) + act('reinstallBrowser', icon('refresh') + (broken ? 'Install again' : 'Try again'), 'btn pink', id) : act('pickBrowser', icon('globe') + 'Pick browser', 'btn pink')
  })
}

// Look

const lookTab = () => {
  const theme = setting('Interface', 'Theme')
  return `<div class="panel"><div class="setting"><span>Theme</span><div class="seg small"><i class="pill"></i>${[['sakura', 'Sakura', 'sun'], ['midnight', 'Midnight', 'moon'], ['custom', 'Own colors', 'palette']].map(([id, label, name]) => `<button type="button" data-do="setTheme" data-id="${id}" aria-selected="${theme === id}">${icon(name)}${label}</button>`).join('')}</div></div>${theme === 'custom' ? buttonRow('Colors', 'editTheme', 'Edit', 'palette') : ''}</div>` +
    panel(sliderRow('General', 'WindowScale', 'Window size', .6, 2, .05, 'percent'), toggleRow('General', 'ScaleFonts', 'Resize text too'), toggleRow('Interface', 'Animations', 'Animations'), toggleRow('Interface', 'LoadingScreen', 'Loading screen'))
}

const soundsTab = () => panel(sliderRow('Interface', 'Sounds', 'Volume', 0, 100, 5, 'volume'), buttonRow('Test', 'testSound', 'Play', 'play'))

const securityTab = () => panel(
  `<div class="setting"><span>Accounts are locked with${small(state.locked ? 'Asked when the app starts' : 'Only this Windows user can open them')}</span><strong class="accent">${state.locked ? 'A password' : 'Windows'}</strong></div>`,
  `<div class="setting"><span>Password</span>${state.locked ? btn('dropPassword', 'Remove', 'x') : ''}${btn('setPassword', state.locked ? 'Change' : 'Set password', 'key', state.locked ? '' : 'pink')}</div>`
) + panel(buttonRow('Accounts of another manager', 'import', 'Import', 'drop', 'Pick its AccountData.json'))

const developerTab = () => panel(toggleRow('Developer', 'DevMode', 'Developer mode', 'Adds security tokens, tickets and fields to the menus'), buttonRow('Log', 'openLog', 'Open', 'note'))

const aboutTab = () => `<div class="about"><img src="assets/Chibi-Clear.png" alt=""><h2>Caliburn</h2><span>Account Manager ${esc(state.version)}</span><div class="lineBar">${btn('checkUpdate', 'Check for updates', 'refresh', 'pink')}${act('link', icon('link') + 'GitHub', 'btn', 'project')}</div></div>` +
  panel(`<div class="setting"><span>License${small('GNU GPL v3')}</span>${act('link', icon('link') + 'Open', 'btn', 'license')}</div>`)

// Colors

const themeColors = [['FormsBG', 'Window'], ['FormsFG', 'Window text'], ['AccountsBG', 'Lists and panels'], ['AccountsFG', 'List text'], ['ButtonsBG', 'Buttons'], ['ButtonsFG', 'Button text'], ['ButtonsBC', 'Accent and borders'], ['TextBoxesBG', 'Text boxes'], ['TextBoxesFG', 'Text box text'], ['TextBoxesBC', 'Text box borders'], ['LabelsBC', 'Label background'], ['LabelsFC', 'Label text']]
const themeSwitches = [['LabelsTransparent', 'Labels without background'], ['DarkTopBar', 'Dark header'], ['ShowHeaders', 'Show column names'], ['LightImages', 'Light icons']]

function applyTheme() {
  const theme = setting('Interface', 'Theme'), own = theme === 'custom', colors = state.theme, body = document.body, yes = name => String(colors[name]).toLowerCase() === 'true'
  body.classList.toggle('custom', own)
  body.classList.toggle('night', theme === 'midnight' || own && yes('DarkTopBar'))
  body.classList.toggle('labels', own && !yes('LabelsTransparent'))
  body.classList.toggle('noHeads', own && !yes('ShowHeaders'))
  body.classList.toggle('darkIcons', own && !yes('LightImages'))
  for (const style of ['Flat', 'Popup', 'Standard', 'System']) body.classList.toggle('buttons-' + style, own && colors.ButtonStyle === style)
  const names = {FormsBG: 'form', FormsFG: 'formText', AccountsBG: 'list', AccountsFG: 'listText', ButtonsBG: 'button', ButtonsFG: 'buttonText', ButtonsBC: 'accent', TextBoxesBG: 'box', TextBoxesFG: 'boxText', TextBoxesBC: 'boxLine', LabelsBC: 'labelBack', LabelsFC: 'label'}
  for (const [key, name] of Object.entries(names)) own ? body.style.setProperty('--c-' + name, colors[key]) : body.style.removeProperty('--c-' + name)
}

function applyLook() {
  applyTheme()
  document.body.classList.toggle('still', !isOn('Interface', 'Animations'))
  const scale = Number(setting('General', 'WindowScale')) || 1
  document.documentElement.style.setProperty('--t', isOn('General', 'ScaleFonts') ? '1px' : 1 / scale + 'px')
}

function setTheme(name) {
  play('theme', name === 'midnight' ? .84 : 1)
  setSetting('Interface', 'Theme', name)
  const change = () => { applyTheme(); drawHeader() }
  if (document.startViewTransition && !document.body.classList.contains('still')) document.startViewTransition(change)
  else change()
}

function editTheme() {
  const before = {...state.theme}
  modal({
    title: 'Own colors', tag: 'Theme', submit: 'Save', size: 'wide', extra: act('importTheme', icon('folder') + 'Open theme', 'btn') + act('resetTheme', icon('refresh') + 'Reset', 'btn'),
    body: `<div class="panels" style="gap:0 18px">${themeColors.map(([key, label]) => `<label class="setting"><span>${label}</span><input type="color" class="swatch" name="${key}" value="${esc(state.theme[key])}"></label>`).join('')}${themeSwitches.map(([key, label]) => `<label class="setting"><span>${label}</span><span class="scope"><input type="checkbox" name="${key}" ${String(state.theme[key]).toLowerCase() === 'true' ? 'checked' : ''} aria-label="${label}"></span></label>`).join('')}</div>${choice('Button style', 'ButtonStyle', [['Flat', 'Flat'], ['Popup', 'Raised on hover'], ['Standard', 'Raised'], ['System', 'Square']], state.theme.ButtonStyle)}`,
    onOpen: form => { form.oninput = form.onchange = () => { state.theme = readTheme(form); applyTheme() } },
    onSubmit: async (values, form) => { state.theme = readTheme(form); await call('theme.save', state.theme); toast('ok', 'Colors saved') },
    onClose: () => { state.theme = before; applyTheme() }
  })
}

const readTheme = form => ({...Object.fromEntries(themeColors.map(([key]) => [key, form.elements[key].value.toUpperCase()])), ...Object.fromEntries(themeSwitches.map(([key]) => [key, form.elements[key].checked ? 'True' : 'False'])), ButtonStyle: form.elements.ButtonStyle.value})

function setPassword(drop = false) {
  modal({
    title: drop ? 'Remove password' : state.locked ? 'Change password' : 'Set password', tag: 'Security', submit: drop ? 'Remove' : 'Save',
    body: (state.locked ? field('Current password', 'current', '', {type: 'password', max: 200}) : '') + (drop ? '<p>Your accounts will be protected by Windows again.</p>' : field('New password', 'password', '', {type: 'password', max: 200}) + field('New password again', 'again', '', {type: 'password', max: 200}) + `<div class="warnBox">${icon('alert')}Without this password the accounts can't be opened.</div>`),
    onSubmit: async ({current = '', password = '', again = ''}) => {
      if (password !== again) return formError('The new passwords are not the same')
      await call('accounts.protect', {password, current})
      state.locked = !drop
      drawSettings()
      toast('ok', drop ? 'Password removed' : 'Password saved')
    }
  })
}

// Updates

on('update', update => {
  settingsView.update = update
  toast('info', 'Version ' + update.version, {title: 'Update available', time: 0, id: 'update', html: `<div>${btn('installUpdate', 'Update', 'drop', 'pink')}</div>`})
})

async function checkUpdate() {
  const update = await call('update.check')
  if (!update) return toast('ok', 'This is the latest version')
  settingsView.update = update
  if (await confirmBox({title: 'Version ' + update.version, tag: 'Update', yes: 'Update', no: 'Later', html: `<div class="note copyable" style="max-height:240px">${esc(update.notes || 'No notes')}</div>`})) installUpdate()
}

function installUpdate() {
  toast('info', '', {title: 'Downloading update', time: 0, id: 'update', html: '<div class="meter"><i style="width:0"></i></div>'})
  return call('update.install').catch(error => { $('#toasts [data-toast=update]')?.leave?.(); throw error })
}

on('progress', ({name, done, total}) => {
  if (name === 'update') { const bar = $('#toasts [data-toast=update] .meter i'); if (bar) bar.style.width = done * 100 + '%'; return }
  if (name === 'sessions') return // the list shows it
  const title = {cookies: 'Adding accounts', logins: 'Logging in'}[name]
  let item = $(`#toasts [data-toast=${name}]`)
  if (done >= total) return void item?.leave?.()
  if (total < 2) return
  item ??= toast('info', '', {title, time: 0, id: name, html: `<div class="meter"><i style="width:0"></i></div>${name === 'logins' ? btn('stopLogins', 'Stop', 'x') : ''}`})
  $('.meter i', item).style.width = done / total * 100 + '%'
})
