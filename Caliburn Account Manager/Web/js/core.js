'use strict'
const $ = (selector, root = document) => root.querySelector(selector)
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)]
const esc = value => String(value ?? '').replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'}[c]))
const wait = ms => new Promise(done => setTimeout(done, ms))
const plural = (n, word) => n.toLocaleString('en') + ' ' + word + (n === 1 ? '' : 's')
const uid = () => crypto.randomUUID()

const paths = {
  alert: 'M12 3L1.8 21h20.4L12 3ZM12 9v5m0 3v.2',
  users: 'M3 20v-2a5 5 0 0 1 5-5h4a5 5 0 0 1 5 5v2M14 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0ZM17 3a4 4 0 0 1 0 8m1 2q4 1 4 6',
  user: 'M4 21v-1a6 6 0 0 1 6-6h4a6 6 0 0 1 6 6v1M16.5 7a4.5 4.5 0 1 1-9 0 4.5 4.5 0 0 1 9 0Z',
  folder: 'M2 6q0-2 2-2h5l3 3h8q2 0 2 2v9q0 2-2 2H4q-2 0-2-2ZM2 10h20',
  search: 'M17.5 10a7.5 7.5 0 1 1-15 0 7.5 7.5 0 0 1 15 0Zm-2 5.5L22 22',
  plus: 'M12 5v14M5 12h14', minus: 'M5 12h14', x: 'M6 6l12 12M6 18 18 6', down: 'M5.5 9l6.5 6.5L18.5 9', right: 'M9 6l6 6-6 6', left: 'M15 6l-6 6 6 6', check: 'M5 12l4.5 4.5L20 6',
  settings: 'M3 7h4m4 0h10M3 17h10m4 0h4M11 7a2 2 0 1 1-4 0 2 2 0 0 1 4 0Zm6 10a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z',
  star: 'M12 2l3 6.5 7 1-5 5 1.1 7-6.1-3.4-6.1 3.4 1.1-7-5-5 7-1Z',
  spark: 'M10 3Q10 12 2 13Q10 14 10 22Q11 14 19 13Q11 12 10 3ZM19 2v6m-3-3h6',
  sort: 'M4 6h12M4 11h8M4 16h5M18 9v12m-4-4 4 4 4-4',
  edit: 'M3 21l5-1L21 7l-4-4L4 16ZM14 6l4 4', copy: 'M8 8H21V21H8ZM4 15H2V2h13v2',
  moon: 'M20 15A9 9 0 0 1 9 4a9 9 0 1 0 11 11ZM18 2v7m-3.5-3.5h7',
  sun: 'M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19M5 19l1.4-1.4M17.6 6.4 19 5',
  play: 'M6 4l14 8-14 8Z', stop: 'M5 5h14v14H5Z', game: 'M7 6h10q3 0 4 5l1 6q-1 5-6-1H8q-5 6-6 1l1-6q1-5 4-5ZM6 11h4M8 9v4m7-1h.1m2.4-2h.1',
  save: 'M5 3h11l5 5v13H3V3ZM8 3v6h7V3M7 21v-7h10v7', box: 'M2 7l10-5 10 5v10l-10 5-10-5Zm0 0 10 5 10-5m-10 5v10M7 4.5l10 5',
  image: 'M3 3h18v18H3ZM3 17l6-6 5 5 3-3 4 5M16 8h.1',
  move: 'M3 7h4l3-3h10v6M3 7v13h10m0-5h9m-4-4 4 4-4 4',
  trash: 'M3 6h18m-15 0 1 15h10l1-15M9 6V3h6v3M10 10v7m4-7v7',
  help: 'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM9 9a3 3 0 1 1 5 2q-2 1-2 3m0 3h.01',
  list: 'M8 5h13M8 12h13M8 19h13M3 5h.1M3 12h.1M3 19h.1', grid: 'M3 3h7v7H3ZM14 3h7v7h-7ZM3 14h7v7H3ZM14 14h7v7h-7Z',
  lock: 'M5 10h14v11H5ZM8 10V7a4 4 0 0 1 8 0v3M12 14v3', key: 'M14.5 9.5a5 5 0 1 1-10 0 5 5 0 0 1 10 0ZM13 13l8 8m-3-3 2.5-2.5M16 16l1.5-1.5',
  link: 'M10 14q-4-4 2-9t8 0q3 4-3 8m-3-3q4 4-2 9t-8 0q-3-4 3-8',
  gear: 'M10 2h4l1 3 3 1 2-.5 2 4-2 2v2l2 2-2 4-3-1-2 1-1 3h-4l-1-3-2-1-3 1-2-4 2-2v-2l-2-2 2-4 3 1 2-1ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0Z',
  note: 'M4 3h16v13l-5 5H4ZM8 8h8m-8 4h6m1 9v-5h5',
  globe: 'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM2 12h20M12 2q5 4 5 10t-5 10q-5-4-5-10T12 2Z',
  eye: 'M1.5 12Q6 5 12 5t10.5 7Q18 19 12 19T1.5 12ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z',
  hidden: 'M4 4l16 16M9.5 5.3Q18 3.5 22.5 12q-1.2 2.2-3 3.9M6 7Q3.5 9 1.5 12 6 19 12 19q2.5 0 4.6-1.1M9.7 9.7a3.5 3.5 0 0 0 4.8 4.8',
  refresh: 'M20 5v5h-5M4 19v-5h5M19.5 10A8 8 0 0 0 5 8M4.5 14A8 8 0 0 0 19 16',
  dots: 'M4.5 12a.5.5 0 1 0 1 0 .5.5 0 1 0-1 0M11.5 12a.5.5 0 1 0 1 0 .5.5 0 1 0-1 0M18.5 12a.5.5 0 1 0 1 0 .5.5 0 1 0-1 0', shrink: 'M3 5h18v14H3ZM12 12h6v4h-6Z', maximize: 'M5 5h14v14H5Z',
  shuffle: 'M3 6h3q4 0 6 6t6 6h3m-3-3 3 3-3 3M3 18h3q2.5 0 4-2.5M14 8.5Q15.5 6 18 6h3m-3-3 3 3-3 3',
  bookmark: 'M6 3h12v18l-6-5-6 5Z', mail: 'M2 5h20v14H2ZM2 6l10 8L22 6',
  shirt: 'M8 3L2 7l2.5 5L7 11v10h10V11l2.5 1L22 7l-6-4q-4 4-8 0Z',
  heart: 'M12 21Q2 14 2 8.5A5 5 0 0 1 12 6.5 5 5 0 0 1 22 8.5Q22 14 12 21Z', ban: 'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM5 5l14 14',
  out: 'M10 3H4v18h6M9 12h12m-4-4 4 4-4 4', phone: 'M7 2h10v20H7ZM11 18.5h2', palette: 'M12 2a10 10 0 1 0 0 20q2.5 0 2-2.5t2-2.5h3q3 0 3-5A10 10 0 0 0 12 2ZM7 11h.1M10 7h.1M15 7h.1M18 11h.1',
  sound: 'M3 9v6h4l6 5V4L7 9ZM17 8q3 4 0 8M20 5q5 7 0 14', bolt: 'M13 2L4 14h7l-1 8 9-12h-7Z', code: 'M8 6l-6 6 6 6M16 6l6 6-6 6M14 3l-4 18',
  clock: 'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM12 6v6l4 3', pin: 'M12 22Q4 14 4 9.5a8 8 0 0 1 16 0Q20 14 12 22ZM15 9.5a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  drop: 'M12 3v12m-5-5 5 5 5-5M4 20h16', robux: 'M12 2l8.7 5v10L12 22l-8.7-5V7ZM9 9h6v6H9Z', pulse: 'M2 12h5l3-8 4 16 3-8h5', info: 'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM12 11v6M12 7h.1'
}

const icon = (name, fill = false) => name ? `<svg viewBox="0 0 24 24" fill="${fill ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[name]}"/></svg>` : ''
const act = (op, html, cls = '', id = '', tip = '') => `<button type="button" data-do="${op}" data-id="${esc(id)}" class="${cls}"${tip ? ` aria-label="${esc(tip)}" title="${esc(tip)}"` : ''}>${html}</button>`
const ic = (op, name, tip, id = '', cls = '', fill = false) => act(op, icon(name, fill), 'ic ' + cls, id, tip)
const btn = (op, text, name = '', cls = '', id = '') => act(op, icon(name, name === 'play' || name === 'stop') + esc(text), 'btn ' + cls, id)
const dd = (key, text, name = '', id = '') => `<div class="dd" data-menu="${key}" data-id="${esc(id)}" role="combobox" tabindex="0" aria-expanded="false" aria-haspopup="menu">${icon(name)}<span class="cut">${esc(text)}</span><span class="chevron">${icon('down')}</span></div>`
const checkbox = (yes, id, op, label) => `<button type="button" data-do="${op}" data-id="${esc(id)}" class="check ${yes ? 'checked' : ''}" role="checkbox" aria-checked="${yes}" aria-label="${esc(label)}">${yes ? icon('check') : ''}</button>`
const seg = (op, options, value, cls = 'subtabs') => `<div class="seg ${cls}" role="tablist"><i class="pill"></i>${options.map(([id, text, name]) => `<button type="button" role="tab" data-do="${op}" data-id="${esc(id)}" aria-selected="${id === value}">${icon(name)}${esc(text)}</button>`).join('')}</div>`

// What the window knows
const state = {
  accounts: [], settings: {}, theme: {}, places: {recent: [], favorites: []}, games: {}, faces: {},
  active: '', group: '', stars: false, checked: new Set(), closed: new Set(), tab: 'Launch',
  mode: 'Place', place: '', target: '', queue: null, version: '', door: 'ready'
}

const setting = (section, name) => state.settings[section]?.[name] ?? ''
const isOn = (section, name) => setting(section, name).toLowerCase() === 'true'

function setSetting(section, name, value) {
  value = String(value)
  if (setting(section, name) === value) return Promise.resolve()
  ;(state.settings[section] ??= {})[name] = value
  return call('settings.set', {section, name, value}).catch(showError)
}

const account = (id = state.active) => state.accounts.find(a => a.id === id)
const shown = a => isOn('General', 'HideUsernames') ? a.alias || '•'.repeat(8) : a.user
const nameOf = a => a.alias || shown(a)
/** What an action applies to: every checked account, or the open one. */
const targets = () => state.checked.size ? state.accounts.filter(a => state.checked.has(a.id)) : [account()].filter(Boolean)
const groupLabel = name => name.replace(/^\d{1,3}\s?/, '') || name
const groupNames = () => [...new Set(state.accounts.map(a => a.group))].sort((a, b) => a.localeCompare(b, 'en', {numeric: true}))

function ago(time) {
  if (!time) return 'Never used'
  const minutes = (Date.now() - time) / 60000
  if (minutes < 2) return 'Just now'
  if (minutes < 60) return Math.floor(minutes) + ' min ago'
  if (minutes < 1440) return Math.floor(minutes / 60) + ' h ago'
  const days = Math.floor(minutes / 1440)
  return days < 60 ? plural(days, 'day') + ' ago' : plural(Math.floor(days / 30), 'month') + ' ago'
}

const compact = number => new Intl.NumberFormat('en', {notation: 'compact', maximumFractionDigits: 1}).format(number)
const face = a => state.faces[a.id] ? `<img src="${esc(state.faces[a.id])}" alt="">` : '<img src="assets/Chibi.png" alt="">'

/** Slides the pink piece of a segmented control under the picked button. */
function slidePills(root = document, instant = false) {
  for (const box of $$('.seg', root)) {
    const pill = $('.pill', box), picked = $('[aria-selected=true],[aria-checked=true]', box)
    if (!pill || !picked) continue
    const x = picked.offsetLeft, width = picked.offsetWidth, y = picked.offsetTop
    if (pill.dataset.x === String(x) && pill.dataset.w === String(width) && pill.dataset.y === String(y)) continue
    const first = pill.dataset.x == null
    if (first || instant) pill.style.transition = 'none'
    pill.style.setProperty('--x', x + 'px')
    pill.style.setProperty('--w', width + 'px')
    pill.style.setProperty('--y', y + 'px')
    if (first || instant) { pill.offsetWidth; pill.style.transition = '' }
    else { pill.classList.remove('squish'); pill.offsetWidth; pill.classList.add('squish') }
    Object.assign(pill.dataset, {x, w: width, y})
  }
}

/** Picks another button of a segmented control without drawing it again. Returns the direction, for sliding content. */
function pickSeg(button) {
  const buttons = $$('button', button.parentElement)
  const before = buttons.findIndex(b => b.getAttribute('aria-selected') === 'true')
  buttons.forEach(b => b.setAttribute('aria-selected', b === button))
  slidePills(button.parentElement.parentElement)
  const now = buttons.indexOf(button)
  play('slide', 0.9 + 0.2 * now / Math.max(1, buttons.length - 1))
  return now < before ? 'swapL' : now > before ? 'swapR' : ''
}

function animate(element, name) {
  if (!element) return
  element.classList.remove(name)
  element.offsetWidth
  element.classList.add(name)
  element.addEventListener('animationend', () => element.classList.remove(name), {once: true})
}

/** Draws again and lets rows glide from their old to their new place. */
function flip(box, selector, draw) {
  const before = new Map($$(selector, box).map(e => [e.dataset.row ?? e.dataset.group, e.getBoundingClientRect().top]))
  draw()
  if (document.body.classList.contains('still')) return
  for (const e of $$(selector, box)) {
    const old = before.get(e.dataset.row ?? e.dataset.group), now = e.getBoundingClientRect().top
    if (old != null && Math.abs(old - now) > 1) e.animate([{translate: `0 ${old - now}px`}, {translate: '0 0'}], {duration: 420, easing: getComputedStyle(document.documentElement).getPropertyValue('--soft')})
  }
}

// A picture from Roblox that is gone leaves the icon that would be there without it.
document.addEventListener('error', event => {
  const image = event.target
  if (image.tagName !== 'IMG' || !/^https:\/\/(?!caliburn\.|photos\.)/.test(image.src)) return
  const box = image.closest('.avatar,.face,.pic,.listitem,button')
  image.outerHTML = icon(box?.matches('.avatar,.face') || box?.closest('#menu') ? 'user' : box?.closest('.outfit,.listitem') ? 'shirt' : 'game')
}, true)
