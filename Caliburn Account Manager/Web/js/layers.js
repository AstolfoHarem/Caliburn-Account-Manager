'use strict'
// Popups. Only the one on top can be used; Escape closes it.
const layers = []

function openLayer(element, close) {
  closeMenu(true)
  const open = layers.find(layer => layer.element === element)
  if (open) { open.close = close; return }
  const before = document.activeElement
  layers.push({element, close, before})
  clearTimeout(element.leaving)
  element.classList.remove('leaving')
  element.hidden = false
  element.style.zIndex = 60 + layers.length
  lockLayers()
  play('open', element.id === 'popup' ? 1.2 : 1)
  play('pop', element.id === 'popup' ? 1.2 : 1, .15)
}

function closeLayer(element) {
  const index = layers.findIndex(layer => layer.element === element)
  if (index < 0) return
  const [{before}] = layers.splice(index, 1)
  closeMenu(true)
  element.classList.add('leaving')
  play('close', element.id === 'popup' ? 1.15 : 1)
  const end = () => { element.hidden = true; element.classList.remove('leaving'); element.replaceChildren() }
  if (document.body.classList.contains('still')) end()
  else element.leaving = setTimeout(end, 170)
  lockLayers()
  if (before?.isConnected) before.focus?.({preventScroll: true})
}

function lockLayers() {
  const top = layers.at(-1)?.element
  $('#shell').inert = !!top
  for (const layer of layers) layer.element.inert = layer.element !== top
}

const topLayer = () => layers.at(-1)?.element ?? null

for (const element of $$('.layer')) {
  element.addEventListener('pointerdown', event => { element.pressedOutside = event.target === element })
  element.addEventListener('click', event => {
    if (event.target === element && element.pressedOutside && element.id !== 'popup') layers.find(layer => layer.element === element)?.close()
  })
}

function trapFocus(root, event) {
  const all = $$('button:enabled,input:enabled:not([type=hidden]),textarea,.dd', root).filter(e => e.getClientRects().length && !e.closest('[inert]'))
  const at = all.indexOf(document.activeElement)
  if (at < 0 || (event.shiftKey ? at === 0 : at === all.length - 1)) {
    event.preventDefault()
    all[event.shiftKey ? all.length - 1 : 0]?.focus()
  }
}

// Sheets: the big popups

/** Opens or redraws the big popup. by = small text under the title. */
function openSheet(kind, title, by, body, close = closeSheet) {
  const sheet = $('#sheet')
  sheet.dataset.kind = kind
  sheet.innerHTML = `<section class="library" role="dialog" aria-modal="true" aria-labelledby="sheetTitle"><div class="band"><h2 id="sheetTitle">${esc(title)} ${icon('spark', true)}</h2>${by ? `<div class="byline">${by}</div>` : ''}${ic('closeSheet', 'x', 'Close')}</div>${body}</section>`
  openLayer(sheet, close)
  slidePills(sheet, true)
  return sheet
}
function closeSheet() { closeLayer($('#sheet')) }
const sheetIs = kind => !$('#sheet').hidden && $('#sheet').dataset.kind === kind && !$('#sheet').classList.contains('leaving')

// Dialogs: small forms

let dialogDone = null

/**
 * submit(values, form) may return false to stay open, or throw to show a message in the form.
 */
function modal({title, tag = '', body, submit, onSubmit, extra = '', size = '', danger = false, cancel = submit ? 'Cancel' : 'Done', onClose, onOpen, closable = true}) {
  const popup = $('#popup')
  dialogDone?.()
  popup.innerHTML = `<section class="dialog ${size}" role="dialog" aria-modal="true" aria-labelledby="dialogTitle"><div class="band">${tag ? `<small>${icon('spark')}${esc(tag)}</small>` : ''}<h2 id="dialogTitle">${esc(title)}</h2>${closable ? ic('closeDialog', 'x', 'Close') : ''}</div>
    <form class="edit" novalidate><div class="inner">${body}<div id="error" role="alert"></div></div><div class="tools">${extra}<div class="flex"></div>${closable && cancel ? btn('closeDialog', cancel) : ''}${submit ? `<button class="btn ${danger ? 'white' : 'pink'}" id="submit">${icon(danger ? 'trash' : 'check')}${esc(submit)}</button>` : ''}</div></form></section>`
  openLayer(popup, () => { if (closable) closeDialog() })
  dialogDone = onClose ?? null

  const form = $('form', popup)
  form.onsubmit = async event => {
    event.preventDefault()
    if (!onSubmit) return
    const values = Object.fromEntries(new FormData(form))
    for (const field of $$('[required]', form))
      if (!field.value.trim()) { field.focus(); return formError('Enter ' + (field.dataset.label ?? 'a value')) }
    const button = $('#submit', form)
    button?.classList.add('busy')
    formError('')
    try {
      if (await onSubmit(values, form) !== false && form.isConnected) { dialogDone = null; closeDialog() }
    } catch (error) { formError(error.message) }
    finally { button?.classList.remove('busy') }
  }
  slidePills(popup, true)
  onOpen?.(form)
  if (!popup.contains(document.activeElement)) ($('input:not([type=hidden],[type=file],[type=range]),textarea', form) ?? $('#submit', form) ?? $('.tools button', form))?.focus({preventScroll: true})
  return form
}

function formError(text) {
  const box = $('#popup #error')
  if (!box) return
  box.textContent = text ?? ''
  if (text) { animate($('#popup .dialog'), 'shake'); play('bad') }
  return false
}

function closeDialog() {
  const done = dialogDone
  dialogDone = null
  closeLayer($('#popup'))
  done?.()
}

const field = (label, name, value = '', {placeholder = '', required = true, type = 'text', max = 110, cls = '', extra = ''} = {}) =>
  `<label>${esc(label)}<input name="${name}" type="${type}" value="${esc(value)}" placeholder="${esc(placeholder)}" maxlength="${max}" class="${cls}" data-label="${esc(label.toLowerCase())}" ${required ? 'required' : ''} autocomplete="off" spellcheck="false" ${extra}></label>`
const area = (label, name, value = '', {placeholder = '', required = false, max = 5000, cls = ''} = {}) =>
  `<label>${esc(label)}<textarea name="${name}" placeholder="${esc(placeholder)}" maxlength="${max}" class="${cls}" data-label="${esc(label.toLowerCase())}" ${required ? 'required' : ''} spellcheck="false">${esc(value)}</textarea></label>`
const choice = (label, name, options, value, more) => `<div class="label">${esc(label)}<div>${pickBox(name, options, value, more)}</div></div>`

/** Yes or no. Resolves to true or false. */
function confirmBox({title, text, html, yes = 'Yes', no = 'Cancel', danger = false, tag = 'Confirm'}) {
  return new Promise(done => modal({
    title, tag, submit: yes, cancel: no, danger, body: html ?? `<p>${esc(text)}</p>`,
    onSubmit: () => { if (danger) play('delete'); done(true) }, onClose: () => done(false)
  }))
}

const nameList = accounts => `<div class="tags">${accounts.map(a => `<span class="badge">${esc(shown(a))}</span>`).join('')}</div>`

// Questions from the app

on('prompt', ({key, name, data}) => {
  if (name !== 'ask') return call('answer', {key, value: null})
  let answer = data.no ? 'no' : 'yes'
  const queue = () => {
    if (!$('#popup').hidden && !$('#popup').classList.contains('leaving')) return setTimeout(queue, 250) // one dialog at a time
    modal({
      title: data.title, tag: 'Caliburn', submit: data.yes, cancel: data.no, danger: data.danger,
      body: `<p>${esc(data.text)}</p>${data.remember ? '<label class="scope"><input type="checkbox" name="remember">Don\'t ask again</label>' : ''}`,
      onSubmit: values => { answer = 'yes' + (values.remember ? '!' : ''); call('answer', {key, value: answer}) },
      onClose: () => call('answer', {key, value: data.no ? 'no' : 'yes'})
    })
    play('info', 1, .12)
  }
  queue()
})

// Notifications

/** kind: ok, info, warn or bad. Stays until closed when time is 0. */
function toast(kind, text, {title = '', time = Math.min(9000, 3000 + text.length * 35), html = '', id = ''} = {}) {
  if (id) $(`#toasts [data-toast="${id}"]`)?.remove()
  const item = document.createElement('div')
  item.className = `toast ${kind} ${time ? '' : 'stay'}`
  item.dataset.toast = id
  item.style.setProperty('--time', time + 'ms')
  item.innerHTML = `<img src="assets/Chibi.png" alt=""><i class="kind">${icon({ok: 'check', info: 'spark', warn: 'alert', bad: 'x'}[kind])}</i><div>${title ? `<b>${esc(title)}</b>` : ''}<span>${esc(text)}</span>${html}</div>`
  const leave = () => {
    if (item.classList.contains('leaving')) return
    item.classList.add('leaving')
    setTimeout(() => item.remove(), 220)
  }
  item.leave = leave
  item.onclick = event => { if (!event.target.closest('button')) leave() }
  if (time && document.body.classList.contains('still')) setTimeout(leave, time)
  else if (time) item.addEventListener('animationend', event => { if (event.animationName === 'drain') leave() })
  const box = $('#toasts')
  box.append(item)
  while (box.children.length > 4) box.firstChild.remove()
  play(kind, 1, .12)
  return item
}

const showError = error => { if (error?.message) toast('bad', error.message) }

/** Runs a click or key action and shows what went wrong. */
async function run(work) {
  try { return await work() }
  catch (error) {
    showError(error)
    if (!(error instanceof Error) || error.stack && !waiting) console.error(error)
  }
}

on('toast', ({kind, text, title}) => toast(kind, text, {title: title ?? ''}))
