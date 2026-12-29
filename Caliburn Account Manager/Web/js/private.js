'use strict'
// Private servers: the dropdown to pick one, and the saved ones with their names and states
const isPrivate = text => /privateServerLinkCode=|linkCode=|roblox\.com\/(?:[a-z-]+\/)?share(?:-links)?\?|^\s*VIP:/i.test(text ?? '')
const isFavorite = place => state.places.favorites.some(p => !p.server && String(p.placeId) === placeIn(place))
const privateFavorites = () => state.places.favorites.filter(p => p.server)

/** What names the server in a link. The same server can be written in more than one way. */
const codeOf = text => /(?:linkCode|share(?:-links)?\?(?:.*&)?code)=([\w-]+)/i.exec(text ?? '')?.[1] ?? /^\s*VIP:\s*(\S+)/i.exec(text ?? '')?.[1] ?? ''

function savedServer(text) {
  const code = codeOf(text).toLowerCase()
  return code ? privateFavorites().find(p => codeOf(p.server).toLowerCase() === code || p.code?.toLowerCase() === code) : undefined
}

const states = {active: ['Active', 'good', 'It can be joined'], inactive: ['Inactive', 'warn', 'The server or its link was turned off'], invalid: ['Invalid', 'bad', 'Roblox does not know this link']}

/** The badge next to a server. short = only when something is wrong. */
function flagOf(p, short = false) {
  const badge = ([text, kind, tip]) => `<span class="flag ${kind}" title="${esc(tip)}">${text}</span>`
  if (state.places.checking?.includes(p.id)) return badge(['Checking', 'wait', 'Asking Roblox'])
  const wrong = p.state && p.state !== 'active'
  return (wrong || p.state && !short ? badge(states[p.state]) : !p.state && !short ? badge(['Not checked', '', 'Roblox gave no answer yet']) : '') + (p.twin ? badge(['Duplicate', 'twin', 'Same server as ' + p.twin]) : '')
}

const gameOf = p => p.game || state.places.recent.concat(state.places.favorites).find(x => !x.server && x.placeId === p.placeId)?.name || (/ \(VIP\)$/.test(p.name) ? p.name.slice(0, -6) : 'Place ' + p.placeId)

// The dropdown

const serverLabel = text => savedServer(text)?.name ?? text

/** Saved servers, and room for an own link. any = a Job ID can be used too. */
function serverMenu(text, {any = false} = {}) {
  const here = Number(placeIn(state.place)), chosen = savedServer(text), known = new Set(privateFavorites().flatMap(p => [codeOf(p.server), p.code]).filter(Boolean).map(code => code.toLowerCase()))
  const option = p => ({label: p.name, note: gameOf(p), icon: 'lock', image: p.icon, flag: flagOf(p, true), value: p.id, place: String(p.placeId), server: p.server})
  const options = [], add = (title, list) => { if (list.length) options.push({title}, ...list) }

  const saved = privateFavorites()
  add(here && saved.some(p => p.placeId === here) ? 'This game' : 'Saved servers', saved.filter(p => p.placeId === here).map(option).concat(saved.some(p => p.placeId === here) ? [] : saved.map(option)))
  if (saved.some(p => p.placeId === here)) add('Other games', saved.filter(p => p.placeId !== here).map(option))
  add('Saved for accounts', state.accounts.filter(a => { const code = isPrivate(a.savedJob) && codeOf(a.savedJob).toLowerCase(); return code && !known.has(code) && known.add(code) }).map(a => ({label: nameOf(a), note: gameName(a.savedPlace) || 'Place ' + a.savedPlace, icon: 'user', image: state.faces[a.id], value: a.savedJob, place: a.savedPlace, server: a.savedJob})))

  if (options.length) options.push('-')
  if (isPrivate(text) && !chosen) options.push({label: 'Save this server', icon: 'star', run: () => saveServer(text, state.place)})
  if (any && text) options.push({label: 'Clear', icon: 'x', value: ''})
  options.push({label: 'Add server', icon: 'plus', run: () => saveServer('')}, {label: 'Manage servers', icon: 'settings', run: () => { servers.saved = 'servers'; openServers('Favorites') }})

  return {
    opened: () => { if (saved.length) call('favorites.check').catch(() => {}) },
    options, value: chosen?.id ?? text, text: chosen ? '' : text, search: true, custom: true, keep: true, width: 300, none: any ? 'Nothing found' : 'Paste a private server link',
    accepts: any ? value => isPrivate(value) || /[\da-f]{8}(-[\da-f]{4}){3}-[\da-f]{12}/i.test(value) : isPrivate,
    same: value => { const p = savedServer(value); return p && option(p) }
  }
}

menus.privates = () => ({...serverMenu(state.target), pick: (value, item) => {
  state.target = item.server ?? value
  state.place = item.place ?? placeIn(value)
  setSetting('General', 'SavedPlaceId', state.place)
  setSetting('General', 'SavedJobId', state.target)
  paintPrivate(true)
}})

const privateBox = () => {
  const saved = savedServer(state.target)
  return `<div class="label"><span class="labelRow">Private server<span id="privateFlag">${saved ? flagOf(saved) : ''}</span></span><div class="pair">${dd('privates', serverLabel(state.target) || 'Paste a link or pick a server', 'lock')}${ic('savePrivate', 'star', saved ? 'Rename' : 'Save server', '', saved ? 'on' : '', !!saved)}</div></div>`
}

function paintStar(star, on) {
  if (!star || star.classList.contains('on') === on) return
  star.classList.toggle('on', on)
  star.innerHTML = icon('star', on)
}

/** Updates the boxes in place, so a button that is being pressed stays where it is. */
function paintPrivate(picked = false) {
  const box = $('.dd[data-menu=privates]', pane), saved = savedServer(state.target)
  if (!box) return picked && inspect()
  $('.cut', box).textContent = serverLabel(state.target) || 'Paste a link or pick a server'
  $('#privateFlag').innerHTML = saved ? flagOf(saved) : ''
  paintStar($('[data-do=savePrivate]', pane), !!saved)
  if (!picked) return
  if ($('#place')) $('#place').value = state.place
  $('.dd[data-menu=games] .cut', pane).textContent = gameName(state.place) || (saved ? gameOf(saved) : 'Pick a game')
  paintStar($('[data-do=favoritePlace]', pane), isFavorite(state.place))
  animate(box, 'shine')
}

// Saving and naming

function saveServer(link, place = '', name = '') {
  const listed = /^VIP:/i.test(link)
  if (link && !isPrivate(link)) throw new Error('This is not a private server link')
  modal({
    title: 'Save server', tag: 'Private servers', submit: 'Save',
    body: field('Name', 'name', name, {required: false, max: 80, placeholder: gameName(placeIn(link) || place) || 'Name of the game'}) + (listed ? '' : field('Link', 'job', link, {max: 1000, placeholder: 'Private server link'})),
    onSubmit: async values => {
      const job = values.job?.trim() ?? link
      if (!isPrivate(job)) return formError('This is not a private server link')
      const twin = savedServer(job)
      if (twin) return formError('Already saved as ' + twin.name)
      const p = await call('favorites.add', {place: listed ? place : placeIn(job) || place, job, name: values.name})
      play('sparkle', 1.2)
      toast('ok', p.name, {title: 'Server saved'})
    }
  })
}

function renameServer(p) {
  modal({title: p.server ? 'Rename server' : 'Rename favorite', tag: p.server ? gameOf(p) : 'Games', submit: 'Rename', body: field('Name', 'name', p.name, {max: 80}), onSubmit: async values => { await call('favorites.rename', {id: p.id, ...values}); toast('ok', 'Renamed') }})
}

/** Without `again` only servers that were not checked for a while are asked about. */
async function checkServers(ids = null, again = false) {
  const {looked, failed, problem} = await call('favorites.check', {ids, again})
  if (!again) return
  const bad = privateFavorites().filter(p => (!ids || ids.includes(p.id)) && p.state && p.state !== 'active').length
  if (failed) toast('warn', problem, {title: plural(failed, 'server') + ' not checked'})
  else if (looked) toast(bad ? 'warn' : 'ok', bad ? `${plural(bad, 'server')} can't be joined` : looked === 1 ? 'The server is active' : 'All servers are active')
}

async function removeTwins() {
  const twins = privateFavorites().filter(p => p.twin)
  if (!await confirmBox({title: 'Remove duplicates', tag: 'Private servers', yes: 'Remove', danger: true, html: twins.map(p => `<div class="listitem">${icon('lock')}<span class="flex cut">${esc(p.name)}</span><small>Same as ${esc(p.twin)}</small></div>`).join('')})) return
  for (const p of twins) await call('favorites.remove', {id: p.id})
  toast('ok', plural(twins.length, 'duplicate') + ' removed')
}

// The list

const savedList = saved => saved.length ? `<div class="lineBar"><label class="slotFind flex" style="height:38px;max-width:none">${icon('search')}<input type="search" id="savedFind" placeholder="Search servers" value="${esc(servers.savedFind)}" spellcheck="false"></label></div><div id="savedRows">${savedRows(saved)}</div>`
  : `<div class="blank">${icon('lock')}No private servers saved</div>`

/** One block for each game, with its servers below. */
function savedRows(saved) {
  const wanted = servers.savedFind.trim().toLowerCase(), games = new Map()
  for (const p of saved) if ((p.name + ' ' + gameOf(p)).toLowerCase().includes(wanted)) games.set(p.placeId, [...games.get(p.placeId) ?? [], p])
  return [...games.values()].map(list => {
    const [first] = list, icons = list.find(p => p.icon)
    return `<section class="savedGame"><div class="savedHead"><span class="pic">${icons ? `<img src="${esc(icons.icon)}" alt="" loading="lazy">` : icon('game')}</span><b class="cut flex">${esc(gameOf(first))}</b><small>${plural(list.length, 'server')}</small></div>${list.map(p =>
      `<div class="savedRow ${p.state && p.state !== 'active' ? 'off' : ''}"><i class="state ${state.places.checking?.includes(p.id) ? 'wait' : p.state ?? ''}"></i><div class="flex"><span class="savedName">${act('renameSaved', `<b class="cut">${esc(p.name)}</b>${icon('edit')}`, 'nameButton', p.id, 'Rename')}${flagOf(p)}</span><small>${p.looked ? 'Checked ' + ago(p.looked).toLowerCase() : 'Never checked'}</small></div><span class="do">${ic('copyServer', 'copy', 'Copy link', p.id)}${ic('favoriteMenu', 'dots', 'More', p.id)}${btn('useServer', 'Pick', '', '', p.id)}${btn('joinSaved', 'Join', 'play', 'pink', p.id)}</span></div>`).join('')}</section>`
  }).join('') || '<div class="blank">No servers found</div>'
}
