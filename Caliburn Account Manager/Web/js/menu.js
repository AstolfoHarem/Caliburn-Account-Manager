'use strict'
// Dropdowns and right-click menus. A dropdown names its options with data-menu, see `menus`.
const menus = {}
const menuBox = $('#menu')
let openedBy = null, menuItems = [], menuBack = [], menuLeaving

/**
 * options: [{label, icon, image, note, count, flag, value, danger, sub, run} | {title} | '-']
 * search = type in the box itself; custom = text that is not in the list can be used too
 * text = what the box starts with; accepts = which text can be used; same = the option that a text stands for; keep = clicking elsewhere uses the text
 */
function openMenu(source) {
  if (openedBy === source) return closeMenu()
  closeMenu(true)

  const menu = menus[source.dataset.menu]?.(source.dataset.id, source)
  if (!menu) return
  openedBy = source
  source.menuInfo = menu
  source.setAttribute('aria-expanded', 'true')
  animate(source, 'shine')

  if (menu.search ?? menu.options.length > 7) {
    const label = $('.cut', source)
    label.hidden = true
    const find = document.createElement('input')
    find.className = 'ddFind'
    find.placeholder = label.textContent
    find.spellcheck = false
    find.setAttribute('aria-label', 'Search')
    if (menu.custom) { find.value = menu.text ?? menu.value ?? ''; queueMicrotask(() => find.select()) }
    source.typed = find.value
    label.after(find)
    find.oninput = () => { drawMenu(filterOptions(menu, find.value), find.value ? 0 : -1); placeMenu(source); play('tick', 1.1) }
    find.focus({preventScroll: true})
  }

  drawMenu(menu.options, -1, menu.value)
  menuBox.className = ''
  menuBox.hidden = false
  placeMenu(source)
  $('.chosen', menuBox)?.scrollIntoView({block: 'center'})
  play('open', 1.15)
  play('pop', 1.2, .09)
  menu.opened?.()
}

function filterOptions(menu, text) {
  const wanted = text.trim().toLowerCase()
  if (!wanted) return menu.options
  const same = menu.same?.(text.trim())
  if (same) return [same]
  const found = menu.options.filter(o => o.label && (o.label + ' ' + (o.note ?? '')).toLowerCase().includes(wanted))
  if (menu.custom && (menu.accepts?.(text.trim()) ?? true) && !found.some(o => o.label.toLowerCase() === wanted)) found.unshift({label: text.trim(), icon: 'plus', value: text.trim(), added: true})
  return found
}

function drawMenu(options, at = -1, value) {
  menuItems = options.filter(o => o !== '-' && !o.title)
  menuBox.innerHTML = (menuBack.length ? `<button data-back role="menuitem">${icon('left')}<span class="flex">Back</span></button><hr>` : '') + options.map(o => {
    if (o === '-') return '<hr>'
    if (o.title) return `<div class="title">${esc(o.title)}</div>`
    const i = menuItems.indexOf(o), chosen = value !== undefined && o.value === value
    return `<button data-item="${i}" role="menuitem" class="${chosen ? 'chosen' : ''} ${o.danger ? 'danger' : ''} ${i === at ? 'at' : ''}">${o.image ? `<img src="${esc(o.image)}" alt="">` : icon(o.icon, o.fill)}<span class="cut flex">${esc(o.label)}${o.note ? `<small class="cut">${esc(o.note)}</small>` : ''}</span>${o.flag ?? ''}${o.count != null ? `<small>${esc(o.count)}</small>` : ''}${o.sub ? icon('right') : chosen ? icon('check') : ''}</button>`
  }).join('') || `<div class="none">${esc(openedBy?.menuInfo?.none ?? 'Nothing found')}</div>`
}

function placeMenu(source) {
  const box = source.getBoundingClientRect()
  menuBox.style.maxHeight = ''
  menuBox.style.width = Math.min(innerWidth - 40, Math.max(source.menuInfo?.width ?? 200, box.width)) + 'px'
  const below = innerHeight - box.bottom - 26, up = menuBox.offsetHeight > below && box.top - 26 > below
  menuBox.style.maxHeight = Math.min(340, Math.max(80, up ? box.top - 26 : below)) + 'px'
  menuBox.classList.toggle('up', up)
  menuBox.style.left = Math.max(20, Math.min(innerWidth - menuBox.offsetWidth - 20, box.left)) + 'px'
  menuBox.style.top = (up ? box.top - menuBox.offsetHeight - 6 : box.bottom + 6) + 'px'
}

/** A menu where the mouse is. */
function pointMenu(event, options) {
  closeMenu(true)
  drawMenu(options)
  menuBox.className = 'point'
  menuBox.hidden = false
  menuBox.style.cssText = 'width:236px'
  const x = event.clientX || 60, y = event.clientY || 60
  menuBox.style.maxHeight = Math.min(640, innerHeight - 40) + 'px'
  menuBox.style.left = Math.max(20, Math.min(innerWidth - 256, x)) + 'px'
  menuBox.style.top = Math.max(20, Math.min(innerHeight - menuBox.offsetHeight - 20, y)) + 'px'
  play('pop', 1.2)
}

function closeMenu(fast = false) {
  if (openedBy) {
    openedBy.setAttribute('aria-expanded', 'false')
    $('.ddFind', openedBy)?.remove()
    const label = $('.cut', openedBy)
    if (label) label.hidden = false
  }
  openedBy = null
  menuBack = []
  clearTimeout(menuLeaving)
  if (menuBox.hidden) return
  if (fast || document.body.classList.contains('still')) { menuBox.hidden = true; return }
  if (!menuBox.classList.contains('leaving')) play('close', 1.2)
  menuBox.classList.add('leaving')
  menuLeaving = setTimeout(() => { menuBox.hidden = true; menuBox.classList.remove('leaving') }, 120)
}

/** Closes a menu because something else was clicked. A link that was pasted into the box is used. */
function leaveMenu(fast) {
  const source = openedBy, menu = source?.menuInfo, text = $('.ddFind', source ?? document.createElement('i'))?.value.trim()
  const used = menu?.keep && text && text !== source.typed && (menu.accepts?.(text) ?? true)
  closeMenu(fast)
  if (used) { const same = menu.same?.(text); menu.pick(same?.value ?? text, same ?? {label: text, value: text, added: true}) }
}

/** Shows news in a menu that is open, without losing the search or the place in the list. */
function refreshMenu() {
  if (!openedBy || !menuOpen() || menuBack.length) return
  const menu = menus[openedBy.dataset.menu]?.(openedBy.dataset.id, openedBy), find = $('.ddFind', openedBy)
  const at = $$('button', menuBox).findIndex(b => b.classList.contains('at')), top = menuBox.scrollTop, typed = find && find.value !== openedBy.typed
  openedBy.menuInfo = menu
  drawMenu(typed ? filterOptions(menu, find.value) : menu.options, at, typed ? undefined : menu.value)
  placeMenu(openedBy)
  menuBox.scrollTop = top
}

const menuOpen = () => !menuBox.hidden && !menuBox.classList.contains('leaving')

function pickItem(i) {
  const item = menuItems[i]
  if (!item) return
  play('press', 1.05)

  if (item.sub) {
    menuBack.push(menuBox.current ?? menuItems)
    const parent = menuBox.innerHTML, items = menuItems
    menuBack[menuBack.length - 1] = {parent, items}
    drawMenu(item.sub)
    animate(menuBox, 'turn')
    keepInside()
    return
  }

  const source = openedBy, menu = source?.menuInfo
  closeMenu()
  source?.focus({preventScroll: true})
  run(async () => {
    if (item.run) await item.run()
    else await menu?.pick?.(item.value, item)
  })
}

function backMenu() {
  const last = menuBack.pop()
  menuItems = last.items
  menuBox.innerHTML = last.parent
  animate(menuBox, 'turn')
  keepInside()
  play('close', 1.3)
}

function keepInside() {
  if (openedBy) return placeMenu(openedBy)
  menuBox.style.top = Math.max(20, Math.min(innerHeight - menuBox.offsetHeight - 20, parseFloat(menuBox.style.top))) + 'px'
}

menuBox.addEventListener('click', event => {
  event.stopPropagation()
  const button = event.target.closest('button')
  if (!button) return
  if ('back' in button.dataset) backMenu()
  else pickItem(Number(button.dataset.item))
})

/** Keys while a menu is open. Returns true when the key was used. */
function menuKey(event) {
  if (!menuOpen()) return false
  const buttons = $$('button', menuBox), at = buttons.findIndex(b => b.classList.contains('at'))

  if (event.key === 'Escape') { const source = openedBy; menuBack.length ? backMenu() : closeMenu(); source?.focus({preventScroll: true}) }
  else if (event.key === 'Tab') { leaveMenu(); return false }
  else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    const next = at < 0 ? (event.key === 'ArrowDown' ? Math.max(0, buttons.findIndex(b => b.classList.contains('chosen'))) : buttons.length - 1) : (at + (event.key === 'ArrowUp' ? -1 : 1) + buttons.length) % buttons.length
    buttons.forEach((b, i) => b.classList.toggle('at', i === next))
    buttons[next]?.scrollIntoView({block: 'nearest'})
    play('hover')
  }
  else if (event.key === 'Enter' || event.key === ' ' && !$('.ddFind', openedBy ?? document.createElement('i'))) (buttons[at] ?? (buttons.length === 1 ? buttons[0] : null))?.click()
  else return false

  event.preventDefault()
  return true
}

document.addEventListener('pointerdown', event => {
  if (menuOpen() && !menuBox.contains(event.target) && !openedBy?.contains(event.target)) leaveMenu()
}, true)
document.addEventListener('scroll', event => { if (menuOpen() && !menuBox.contains(event.target) && !openedBy?.contains(event.target)) closeMenu() }, true)
addEventListener('resize', () => closeMenu(true))
addEventListener('blur', () => { if (menuOpen()) closeMenu() })

// Dropdowns inside forms keep their value in a hidden input.
const formMenus = new Map()

/** options: [[value, label, icon?, note?]] or ['value'] */
function pickBox(name, options, value, {icon: name2 = '', custom = false, search} = {}) {
  const key = 'form' + (formMenus.size + 1)
  const list = options.map(o => Array.isArray(o) ? {value: o[0], label: o[1], icon: o[2] || name2, note: o[3]} : {value: o, label: o, icon: name2})
  formMenus.set(key, {options: list, custom, search})
  const picked = list.find(o => o.value === value)
  return `<input type="hidden" name="${name}" value="${esc(value)}" data-for="${key}">` + dd('form', picked?.label ?? value ?? '', picked?.icon || name2, key)
}

menus.form = (key, source) => {
  const menu = formMenus.get(key), input = $(`[data-for="${key}"]`, source.parentElement)
  return {...menu, value: input.value, pick: (value, item) => {
    if (item.added) menu.options.push({value, label: value, icon: menu.options[0]?.icon})
    input.value = value
    $('.cut', source).textContent = item.label
    input.dispatchEvent(new Event('change', {bubbles: true}))
  }}
}
