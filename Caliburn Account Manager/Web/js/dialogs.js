'use strict'
// Dialogs for accounts: adding, editing, groups and the tools of one account
const card = (op, title, text, name, id = '') => act(op, `<span>${icon(name)}</span><b class="cut">${esc(title)}</b><small>${esc(text)}</small>`, 'choiceCard', id)

function addAccount() {
  modal({
    title: 'Add account', tag: 'Accounts', size: 'wide', cancel: 'Close',
    body: `<div class="choiceCards">${card('addLogin', 'Log in', 'Opens a browser', 'user')}${card('addCookie', 'Cookies', 'One or many', 'key')}${card('addBulk', 'User:Password list', 'Logs in one by one', 'list')}${card('addCustom', 'Link and script', 'Your own page', 'code')}${card('import', 'Another manager', 'Copies its accounts', 'drop')}${card('pickBrowser', 'Browser', currentBrowser(), 'globe')}</div>`
  })
}

async function addLogin() {
  closeDialog()
  toast('info', 'Log in to Roblox in the window that opens', {id: 'login'})
  const name = await call('login')
  if (name) toast('ok', name + ' was added')
}

async function loginAgain(a) {
  toast('info', 'Log in as ' + shown(a), {id: 'login'})
  const name = await call('login.again', {id: a.id})
  if (name) toast('ok', name + ' is signed in again')
}

function addCookies(text = '') {
  modal({
    title: 'Add cookies', tag: 'Accounts', size: 'wide', submit: 'Add',
    body: area('Cookies, one per line', 'text', text, {required: true, max: 5000000, cls: 'code tall', placeholder: '_|WARNING:-DO-NOT-SHARE-THIS…'}),
    onSubmit: async values => {
      const {added, failed, problem} = await call('accounts.addCookies', values)
      if (!added.length) throw new Error(problem || 'These cookies do not work')
      toast(failed ? 'warn' : 'ok', failed ? `${plural(failed, 'cookie')} did not work` : added.length === 1 ? added[0] : added.slice(0, 5).join(', ') + (added.length > 5 ? '…' : ''), {title: plural(added.length, 'account') + ' added'})
    }
  })
}

function addBulk() {
  modal({
    title: 'Log in a list', tag: currentBrowser(), size: 'wide', submit: 'Start',
    body: area('User:Password, one per line', 'text', '', {required: true, max: 5000000, cls: 'code tall', placeholder: 'Username:Password'}),
    onSubmit: values => { run(async () => { const {added, total} = await call('login.bulk', values); toast(added === total ? 'ok' : 'warn', `${added} of ${plural(total, 'account')} added`) }) }
  })
}

const scriptWarning = `<div class="warnBox">${icon('alert')}Only run scripts you trust. They can use the account.</div>`

function addCustom() {
  modal({
    title: 'Link and script', tag: currentBrowser(), size: 'wide', submit: 'Open',
    body: field('Link', 'url', 'https://www.roblox.com/login', {max: 2000}) + area('JavaScript', 'script', '', {cls: 'code', max: 100000}) + `<label class="row">Windows<span class="flex"></span>${stepper('count', 1, 1, 15)}</label>` + scriptWarning,
    onSubmit: values => { run(async () => { const added = await call('login.custom', {...values, count: Number(values.count)}); if (added) toast('ok', plural(added, 'account') + ' added') }) }
  })
}

const stepper = (name, value, min, max, step = 1, more = '') => `<span class="stepper" data-min="${min}" data-max="${max}" data-step="${step}"><button type="button" data-do="step" data-id="-1" aria-label="Less">${icon('minus')}</button><input name="${name}" value="${esc(value)}" inputmode="decimal" ${more}><button type="button" data-do="step" data-id="1" aria-label="More">${icon('plus')}</button></span>`

function browseDialog(kind) {
  const accounts = targets()
  modal({
    title: {url: 'Open a link', script: 'Link and script', group: 'Join a group'}[kind], tag: currentBrowser(), submit: 'Open', size: kind === 'script' ? 'wide' : '',
    body: nameList(accounts) + (kind === 'group' ? field('Group link or ID', 'group', '', {max: 500}) : field('Link', 'url', 'https://www.roblox.com/', {max: 2000})) + (kind === 'script' ? area('JavaScript', 'script', '', {cls: 'code', max: 100000}) + scriptWarning : ''),
    onSubmit: values => { run(() => browse(values, accounts)) }
  })
}

// Import

async function importAccounts(folder = '', password = '') {
  const answer = await call('accounts.import', {folder, password})
  if (answer.result.locked) {
    modal({
      title: 'Password needed', tag: 'Import', submit: 'Import', body: '<p>These accounts are locked with a password.</p>' + field('Password', 'password', '', {type: 'password'}),
      onSubmit: async values => imported((await call('accounts.import', {folder: answer.folder, password: values.password})).result)
    })
    return
  }
  imported(answer.result)
}

function imported({added, updated, games}) {
  if (!$('#popup').hidden) closeDialog()
  toast('ok', [added && plural(added, 'account') + ' added', updated && plural(updated, 'login') + ' updated', games && plural(games, 'favorite game')].filter(Boolean).join(', ') || 'Everything was already here', {title: 'Import finished'})
}

// Editing

function editAccount(a = account()) {
  if (!a) return
  modal({
    title: 'Edit account', tag: '@' + shown(a), submit: 'Save', extra: act('remove', icon('trash') + 'Remove', 'btn danger'),
    body: field('Alias', 'alias', a.alias, {required: false, max: 50, placeholder: a.user}) + choice('Group', 'group', groupNames().map(g => [g, groupLabel(g), 'folder']), a.group, {custom: true, search: true}) + area('Description', 'desc', a.desc) +
      field('Saved password', 'password', '', {required: false, type: 'password', max: 200, placeholder: a.hasPassword ? 'Keep the saved one' : 'None'}) +
      `<label class="scope"><input type="checkbox" name="keepCookie" ${a.keepCookie ? 'checked' : ''}>Never renew this login automatically</label>`,
    onSubmit: async values => {
      const changed = {alias: values.alias.trim(), group: values.group, desc: values.desc, keepCookie: !!values.keepCookie}
      if (values.password) changed.password = values.password
      await call('accounts.edit', {ids: [a.id], values: changed})
      toast('ok', 'Saved')
      if (changed.group !== a.group) setTimeout(() => { drawHeader(); flip(list, '.account', () => drawRows()) }, 90)
    }
  })
}

function describeMany(accounts) {
  modal({
    title: 'Description', tag: plural(accounts.length, 'account'), submit: 'Save', body: nameList(accounts) + area('Description', 'desc'),
    onSubmit: async values => { await call('accounts.edit', {ids: accounts.map(a => a.id), values: {desc: values.desc}}); toast('ok', 'Saved') }
  })
}

async function removeAccounts(accounts = targets()) {
  if (!accounts.length) return
  const games = accounts.reduce((sum, a) => sum + gamesOf(a.id).length, 0)
  if (!await confirmBox({
    title: accounts.length > 1 ? `Remove ${accounts.length} accounts` : 'Remove account', tag: 'Remove', yes: 'Remove', danger: true,
    html: nameList(accounts) + `<p>${accounts.length > 1 ? 'Their logins' : 'The login'}${games ? ' and ' + plural(games, 'stored game') : ''} will be removed from this app.</p>`
  })) return
  for (const a of accounts) if (gamesOf(a.id).length) { delete state.games[a.id]; await call('store.set', {account: a.id, games: []}) }
  await call('accounts.remove', {ids: accounts.map(a => a.id)})
  toast('ok', plural(accounts.length, 'account') + ' removed')
}

// Groups

function moveAccounts() {
  const accounts = targets()
  if (!accounts.length) throw new Error('Pick an account first')
  modal({
    title: 'Move to group', tag: plural(accounts.length, 'account'), submit: 'Move',
    body: nameList(accounts) + choice('Group', 'group', groupNames().map(g => [g, groupLabel(g), 'folder']), accounts[0].group, {custom: true, search: true}),
    onSubmit: async values => {
      await call('accounts.edit', {ids: accounts.map(a => a.id), values: {group: values.group}})
      state.checked.clear()
      toast('ok', 'Moved to ' + groupLabel(values.group || 'Default'))
      setTimeout(() => { drawHeader(); flip(list, '.account', () => drawRows()) }, 90)
    }
  })
}

function manageGroups() {
  modal({
    title: 'Groups', tag: 'Accounts', body: groupNames().map(g => `<div class="listitem">${icon('folder')}<span class="flex cut">${esc(groupLabel(g))}${groupLabel(g) !== g ? ` <small>(${esc(g)})</small>` : ''}</span><small>${state.accounts.filter(a => a.group === g).length}</small>${ic('renameGroup', 'edit', 'Rename', g)}${g === 'Default' ? '<span style="width:30px"></span>' : ic('removeGroup', 'trash', 'Remove', g)}</div>`).join('') +
      '<small>Groups are sorted by name. Start a name with a number to choose its place, like "1 Main". The number is hidden.</small>'
  })
}

function renameGroup(name) {
  modal({
    title: 'Rename group', tag: 'Groups', submit: 'Rename', body: field('Name', 'to', name, {max: 60}),
    onSubmit: async ({to}) => {
      if (state.group === name) state.group = to.trim()
      await call('accounts.renameGroup', {from: name, to})
      setTimeout(manageGroups, 200)
    }
  })
}

async function removeGroup(name) {
  if (!await confirmBox({title: 'Remove group', text: `The accounts of ${groupLabel(name)} move to Default.`, yes: 'Remove', danger: true})) return
  await call('accounts.renameGroup', {from: name, to: ''})
}

// Tools of one account

function oneAccount() {
  const accounts = targets()
  if (accounts.length !== 1) throw new Error(accounts.length ? 'Pick a single account for this' : 'Pick an account first')
  if (accounts[0].expired) throw new Error('Log in again first')
  return accounts[0]
}

/** A small form that changes one thing on Roblox. */
function tool(a, title, body, submit, op, done, more = {}) {
  modal({title, tag: '@' + shown(a), body, submit, onSubmit: async values => { await call(op, {id: a.id, ...values}); toast('ok', done); delete factsOf[a.id] }, ...more})
}

const tools = {
  quickLogin: async a => {
    const code = await call('clipboard.code').catch(() => '')
    modal({
      title: 'Quick Log In', tag: '@' + shown(a), submit: 'Next',
      body: `<div class="warnBox">${icon('alert')}Only enter a code you asked for yourself. Anyone whose code you enter gets into this account.</div>` + field('Code from the other device', 'code', code, {max: 6, cls: 'bigCode'}),
      onSubmit: async ({code}) => {
        const {device, location} = await call('me.enterCode', {id: a.id, code})
        setTimeout(() => tool(a, 'Is this you?', `<div class="listitem">${icon('phone')}<span class="flex">Device</span><strong>${esc(device)}</strong></div><div class="listitem">${icon('pin')}<span class="flex">Location</span><strong>${esc(location)}</strong></div>`, 'Yes, log in', 'me.confirmCode', 'The other device is signed in', {onSubmit: async () => { await call('me.confirmCode', {id: a.id, code}); toast('ok', 'The other device is signed in') }}), 200)
      }
    })
  },
  password: a => tool(a, 'Change password', field('Current password', 'current', '', {type: 'password', max: 200, required: !a.hasPassword, placeholder: a.hasPassword ? 'Use the saved one' : ''}) + field('New password', 'next', '', {type: 'password', max: 200}) + field('New password again', 'again', '', {type: 'password', max: 200}), 'Change', '', '', {
    onSubmit: async ({current, next, again}) => {
      if (next !== again) return formError('The new passwords are not the same')
      await call('me.password', {id: a.id, current, next})
      toast('ok', 'Password changed')
    }
  }),
  email: a => tool(a, 'Change email', field('New email', 'email', '', {type: 'email', max: 200}) + field('Password', 'password', '', {type: 'password', max: 200, required: !a.hasPassword, placeholder: a.hasPassword ? 'Use the saved one' : ''}), 'Change', 'me.email', 'Roblox sent an email to confirm it'),
  displayName: a => tool(a, 'Display name', field('New display name', 'name', '', {max: 20}), 'Change', 'me.displayName', 'Display name changed'),
  accountPin: a => tool(a, 'Unlock PIN', field('Account PIN', 'pin', '', {max: 4, cls: 'bigCode', type: 'password', extra: 'inputmode="numeric"'}), 'Unlock', 'me.pin', 'Unlocked for 5 minutes'),
  friends: async () => {
    const accounts = targets(), a = accounts.length === 1 && !accounts[0].expired ? accounts[0] : null
    modal({
      title: 'Friends', tag: a ? '@' + shown(a) : plural(accounts.length, 'account'), cancel: 'Close',
      body: field('Username', 'user', '', {placeholder: 'Username or ID', max: 40}) + `<div class="tools2">${act('friendAdd', icon('plus') + 'Add friend', 'toolTile')}${a ? act('friendBlock', icon('ban') + 'Block or unblock', 'toolTile') + act('unblockAll', icon('check') + 'Unblock everyone', 'toolTile') : ''}${act('userPage', icon('link') + 'Open profile', 'toolTile')}</div>` + (a ? '<div id="privacy"></div>' : '')
    })
    if (!a) return
    const {value, options} = await call('me.privacy', {id: a.id})
    const box = $('#privacy')
    if (!box || !options.length) return
    box.innerHTML = choice('Who can join this account', 'privacy', options.map(o => [o, words(o), 'users']), value)
    $('[name=privacy]', box).onchange = event => run(async () => { await call('me.setPrivacy', {id: a.id, value: event.target.value}); toast('ok', 'Saved') })
  }
}

const words = text => text.replace(/([a-z])([A-Z])/g, '$1 $2').replace(/^./, c => c.toUpperCase()).replace(/(?<=\s)[A-Z](?=[a-z])/g, c => c.toLowerCase())

const typedUser = () => {
  const input = $('#popup [name=user]')
  if (!input.value.trim()) { input.focus(); throw new Error('Enter a username') }
  return input.value.trim()
}

async function signOutOthers() {
  const a = oneAccount()
  if (!await confirmBox({title: 'Sign out others', text: `Every other device and app that uses ${shown(a)} is signed out. This app stays signed in.`, yes: 'Sign out', danger: true})) return
  await call('me.signOutOthers', {id: a.id})
  toast('ok', 'Other devices are signed out')
}

async function showFields(a = account()) {
  const fields = await call('accounts.fields', {id: a.id})
  modal({
    title: 'Fields', tag: '@' + shown(a), submit: 'Set', cancel: 'Close', size: 'wide',
    body: (fields.map(f => `<div class="listitem"><strong class="cut" style="width:38%">${esc(f.name)}</strong><span class="flex cut copyable">${esc(f.value)}</span></div>`).join('') || '<p>No fields yet</p>') + field('Name', 'name', '', {max: 100}) + field('Value', 'value', '', {required: false, max: 5000, placeholder: 'Empty removes the field'}),
    onSubmit: async values => { await call('accounts.setField', {id: a.id, ...values}); setTimeout(showFields, 200, a) }
  })
}

// Opening locked or damaged accounts

function openDoor(door) {
  state.door = door.state
  if (door.accounts) {
    state.accounts = door.accounts
    state.active = account(localStorage.active)?.id ?? state.accounts[0]?.id ?? ''
    fillPlace(account())
  }
  if ($('#shell').hidden) return
  drawAll()
  if (door.state === 'locked') askPassword(door)
  if (door.state === 'broken') askBackup(door)
}

function askPassword(door) {
  modal({
    title: 'Unlock accounts', tag: 'Password', submit: 'Unlock', closable: false, body: field('Password', 'password', '', {type: 'password', max: 200}),
    extra: door.backup ? act('useBackup', icon('refresh') + 'Use backup', 'btn') : '',
    onSubmit: async values => { const next = await call('accounts.unlock', values); play('sparkle', 1.2); setTimeout(openDoor, 180, next) }
  })
}

function askBackup(door) {
  modal({
    title: 'Accounts not readable', tag: 'Problem', closable: false, body: `<p>${esc(door.problem)}</p>`,
    extra: (door.backup ? act('useBackup', icon('refresh') + 'Use backup', 'btn pink') : '') + act('startOver', icon('plus') + 'Start empty', 'btn')
  })
  play('warn', 1, .2)
}

function help() {
  const keys = (...names) => names.map(name => `<kbd>${name}</kbd>`).join(' ')
  modal({
    title: 'Shortcuts', tag: 'Help', body: [
      [keys('Ctrl F'), 'Search accounts, games and slots'], [keys('↑', '↓'), 'Move through the list'], [keys('Enter'), 'Join with the open account'], [keys('Space'), 'Select the open account'],
      [keys('Ctrl A'), 'Select every account'], [keys('F2'), 'Edit'], [keys('Delete'), 'Remove'], [keys('Esc'), 'Close or clear'], [keys('Right click'), 'Open the account menu'], [keys('Shift click'), 'Select a range'], [keys('Drag'), 'Change the order or group']
    ].map(([key, text]) => `<div class="listitem"><span style="width:112px;flex:none">${key}</span>${text}</div>`).join('')
  })
}
