'use strict'
// Game storage: what each account owns, in slots with notes and pictures
const library = $('#library'), viewer = $('#viewer')
let slotFilter = '', pickedHit = null, gallery = null

const selectedGame = JSON.parse(localStorage.games ?? '{}')
function selectGame(accountId, gameId) {
  selectedGame[accountId] = gameId
  localStorage.games = JSON.stringify(selectedGame)
}

/** The account and game that slots are edited in: the search hit, or what the popup shows. */
const place = () => {
  if (pickedHit) return {a: account(pickedHit.a), g: gamesOf(pickedHit.a).find(g => g.id === pickedHit.g)}
  const a = account(), games = gamesOf(a?.id)
  return {a, g: games.find(g => g.id === selectedGame[a?.id]) ?? games[0]}
}

async function saveGames(id) {
  await call('store.set', {account: id, games: state.games[id] ?? []})
  if (!$('#finder').hidden) drawHits(true)
  if (!library.hidden) drawLibrary()
  inspect()
}

const picture = name => `<img src="${esc(photoUrl(name))}" alt="Picture">`

function openLibrary() {
  if (!account()) return
  slotFilter = ''
  drawLibrary()
  openLayer(library, closeLibrary)
  $$('#cards>*').forEach((card, i) => { card.style.animation = `rise .45s ${Math.min(i, 9) * .035}s var(--soft) backwards` })
}

function closeLibrary() {
  closeLayer(library)
}

function drawLibrary() {
  const {a, g} = {...place()}, top = $('#cards')?.scrollTop ?? 0
  library.innerHTML = `<section role="dialog" aria-modal="true" aria-labelledby="libraryTitle" class="library"><div class="band"><h2 id="libraryTitle">Game storage ${icon('spark', true)}</h2><div class="byline"><b class="cut">@${esc(shown(a))}</b>${statusBadge(a)}</div>${ic('closeLibrary', 'x', 'Close')}</div>` +
    (g ? `<div class="gameBar">${dd('stored', g.name, 'game')}${ic('editGame', 'edit', 'Edit game')}${btn('newGame', 'Add game', 'plus')}${act('editGame', icon('note') + `<span class="cut">${esc(g.note || 'Add notes')}</span>`, 'gameNote', '', g.note || 'Add notes')}${g.place ? btn('useGame', 'Use for launch', 'play') : ''}</div>
      <div class="slotBar">${icon('box')}<h2>Slots</h2><span class="badge" id="slotCount"></span><div class="rule"></div><label class="slotFind">${icon('search')}<input type="search" id="slotQuery" aria-label="Find slots" placeholder="Search slots" value="${esc(slotFilter)}"><kbd>Ctrl F</kbd></label>${scopeBox()}${btn('newSlot', 'Add slot', 'plus', 'pink')}</div><div id="cards"></div>`
      : `<div class="blank emptyGame">${icon('game')}<h2>No games yet</h2>${btn('newGame', 'Add game', 'plus', 'pink')}</div>`) + '</section>'
  if (!g) return
  $('#slotQuery').oninput = event => { slotFilter = event.target.value; drawSlots() }
  drawSlots()
  $('#cards').scrollTop = top
}

function drawSlots() {
  const {g} = place(), text = slotFilter.trim().toLowerCase()
  const found = g.slots.filter(s => (s.name + ' ' + s.note).toLowerCase().includes(text))
  $('#slotCount').textContent = text ? found.length + ' / ' + g.slots.length : g.slots.length
  $('#cards').innerHTML = found.map(s => {
    const n = s.photos.length, number = String(g.slots.indexOf(s) + 1).padStart(2, '0')
    const cover = (n ? picture(s.photos[0]) + `<span class="photoTag">${icon('image')}${n}</span>` : `<span class="attachEmpty">${icon('image')}Add pictures</span>`) + `<span class="number">${number}</span>`
    return `<article>${act(n ? 'viewPhoto' : 'slot', cover, 'cover', s.id, n ? 'View pictures' : 'Add pictures')}<div class="slotTitle">${act('slot', `<span class="cut">${esc(s.name)}</span>`, 'flex', s.id, s.name)}${ic('slot', 'edit', 'Edit', s.id)}${ic('removeSlot', 'trash', 'Remove', s.id, 'discard')}</div>${act('slot', `<span>${esc(s.note || 'Add notes')}</span>`, 'slotInfo', s.id, 'Edit notes')}</article>`
  }).join('') + (text ? (found.length ? '' : `<div class="blank">No slots found${btn('clearSlots', 'Clear search')}</div>`) : act('newSlot', `<span>${icon('plus')}</span>Add slot`, 'addTile'))
}

menus.stored = () => {
  const {a, g} = place()
  return {value: g?.id, options: [...gamesOf(a.id).map(x => ({label: x.name, icon: 'game', image: x.icon, value: x.id, count: x.slots.length})), '-', {label: 'Add game', icon: 'plus', run: () => editGame(true)}], pick: id => { selectGame(a.id, id); slotFilter = ''; drawLibrary() }}
}

function editGame(fresh) {
  const {a, g} = place(), old = fresh ? null : g
  modal({
    title: old ? 'Edit game' : 'Add game', tag: '@' + shown(a), submit: old ? 'Save' : 'Add', extra: old ? act('removeGame', icon('trash') + 'Remove', 'btn danger') : '',
    body: (old ? field('Game', 'name', old.name) : choice('Game', 'name', [...new Map([...state.places.favorites, ...state.places.recent].map(p => [p.name, [p.name, p.name, 'game']])).values()], '', {custom: true, search: true})) + field('Place ID', 'place', old?.place, {required: false, placeholder: 'Optional'}) + area('Notes', 'note', old?.note, {max: 4000}),
    onOpen: form => {
      if (old) return
      $('.dd .cut', form).textContent = 'Pick or type a game'
      $('[name=name]', form).onchange = event => { const known = [...state.places.favorites, ...state.places.recent].find(p => p.name === event.target.value); if (known) $('[name=place]', form).value = known.placeId }
    },
    onSubmit: async values => {
      const games = state.games[a.id] ??= [], name = values.name.trim(), id = placeIn(values.place)
      if (!name) return formError('Enter a game')
      if (values.place.trim() && !id) return formError('The Place ID only has numbers')
      if (games.some(x => x !== old && x.name.toLowerCase() === name.toLowerCase())) return formError('This game is already here')
      const game = old ?? {id: uid(), slots: []}
      Object.assign(game, {name, place: id, note: values.note.trim()})
      if (!old) { games.push(game); selectGame(a.id, game.id) }
      const known = [...state.places.favorites, ...state.places.recent].find(p => String(p.placeId) === id)
      if (known?.icon) game.icon = known.icon
      await saveGames(a.id)
      toast('ok', old ? 'Saved' : name + ' was added')
    }
  })
}

async function removeGame() {
  const {a, g} = place()
  if (!await confirmBox({title: 'Remove game', text: `${g.name} and its ${plural(g.slots.length, 'slot')} will be removed from ${nameOf(a)}.`, yes: 'Remove', danger: true})) return
  state.games[a.id] = gamesOf(a.id).filter(x => x !== g)
  await saveGames(a.id)
  toast('ok', 'Removed')
}

async function removeSlot(id) {
  const {a, g} = place(), slot = g.slots.find(s => s.id === id)
  if (!await confirmBox({title: 'Remove slot', text: `${slot.name}${slot.photos.length ? ' and its ' + plural(slot.photos.length, 'picture') : ''} will be removed.`, yes: 'Remove', danger: true})) return
  g.slots.splice(g.slots.indexOf(slot), 1)
  await saveGames(a.id)
  toast('ok', 'Removed')
}

function editSlot(id) {
  const {a, g} = place(), old = g.slots.find(s => s.id === id), photos = [...old?.photos ?? []]
  const form = modal({
    title: old ? 'Edit slot' : 'Add slot', tag: nameOf(a) + ' / ' + g.name, submit: old ? 'Save' : 'Add',
    extra: old ? ic('removeSlot', 'trash', 'Remove', old.id, 'danger') + ic('copySlot', 'copy', 'Duplicate', old.id) : '',
    body: field('Name', 'name', old?.name) + area('Notes', 'note', old?.note, {max: 4000}) + `<div class="label">Pictures<div id="images"></div><label id="attach">${icon('image')}Pick, drop or paste<input type="file" accept="image/jpeg,image/png,image/webp,image/gif" multiple id="files"></label><small>Up to 6, 5 MB each</small></div>`,
    onSubmit: async values => {
      const slot = old ?? {id: uid()}
      Object.assign(slot, {name: values.name.trim(), note: values.note.trim(), photos})
      if (!old) g.slots.push(slot)
      await saveGames(a.id)
      toast('ok', 'Saved')
      if (!old) $('#cards article:last-of-type')?.scrollIntoView({block: 'nearest'})
    }
  })

  const images = $('#images', form), drop = $('#attach', form)
  const draw = () => { images.innerHTML = photos.map((name, i) => `<div><button type="button" data-view="${i}" aria-label="View">${picture(name)}</button><button type="button" data-delete="${i}" aria-label="Remove">${icon('x')}</button></div>`).join('') }
  draw()

  images.onclick = event => {
    const button = event.target.closest('button')
    if (button?.dataset.delete) { photos.splice(Number(button.dataset.delete), 1); play('delete'); draw() }
    else if (button) openGallery({name: old?.name || 'Pictures', note: '', photos}, Number(button.dataset.view))
  }

  const add = files => run(async () => {
    for (const file of files) {
      if (photos.length >= 6) return formError('A slot holds up to 6 pictures')
      if (!/^image\/(png|jpeg|gif|webp)$/.test(file.type) || file.size > 5 * 1024 * 1024) return formError('Use a PNG, JPG, WebP or GIF of up to 5 MB')
      drop.classList.add('busy')
      try {
        const bytes = new Uint8Array(await file.arrayBuffer())
        let text = ''
        for (let i = 0; i < bytes.length; i += 32768) text += String.fromCharCode(...bytes.subarray(i, i + 32768))
        photos.push(await call('store.photo', {data: btoa(text)}))
        play('pop')
        draw()
      } finally { drop.classList.remove('busy') }
    }
  })

  $('#files', form).onchange = event => { add([...event.target.files]); event.target.value = '' }
  drop.ondragover = event => { event.preventDefault(); drop.classList.add('over') }
  drop.ondragleave = () => drop.classList.remove('over')
  drop.ondrop = event => { event.preventDefault(); event.stopPropagation(); drop.classList.remove('over'); add([...event.dataTransfer.files]) }
  form.onpaste = event => { if (event.clipboardData.files.length) { event.preventDefault(); add([...event.clipboardData.files]) } }
}

async function copySlot(id) {
  const {a, g} = place(), slot = g.slots.find(s => s.id === id), copy = {...structuredClone(slot), id: uid(), name: slot.name + ' (copy)'}
  g.slots.splice(g.slots.indexOf(slot) + 1, 0, copy)
  await saveGames(a.id)
  editSlot(copy.id)
}

// Pictures in full size

function openGallery(slot, index = 0) {
  gallery = {slot, index}
  drawGallery()
  openLayer(viewer, () => closeLayer(viewer))
}

function drawGallery() {
  const {slot, index} = gallery, n = slot.photos.length
  viewer.innerHTML = `<section role="dialog" aria-modal="true" aria-label="Pictures"><div class="photoTop"><h2 class="flex cut">${esc(slot.name)}</h2><span class="badge">${index + 1} / ${n}</span>${ic('closeViewer', 'x', 'Close')}</div><div class="lightbox">${n > 1 ? ic('turnPhoto', 'left', 'Previous', '-1', 'prev') : ''}${picture(slot.photos[index])}${n > 1 ? ic('turnPhoto', 'right', 'Next', '1') : ''}</div>${slot.note ? `<p>${esc(slot.note)}</p>` : ''}</section>`
}

function turnPhoto(step) {
  const n = gallery.slot.photos.length
  if (n < 2) return
  gallery.index = (gallery.index + step + n) % n
  drawGallery()
  $('.lightbox img', viewer).animate([{translate: step * 80 + 'px 0', opacity: 0}, {translate: '0 0', opacity: 1}], {duration: 380, easing: getComputedStyle(document.documentElement).getPropertyValue('--soft')})
  play('slide', step > 0 ? 1.1 : .9)
}
