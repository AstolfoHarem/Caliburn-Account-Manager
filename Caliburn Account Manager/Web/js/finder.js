'use strict'
// Search through the slots of every account and game
const finder = $('#finder')
let hits = []

const scopeBox = (checked = false) => `<label class="scope"><input type="checkbox" class="allSlots" ${checked ? 'checked' : ''}>Search all slots</label>`

function openFinder() {
  const from = $('#slotQuery') ?? search
  finder.innerHTML = `<section class="library" role="dialog" aria-modal="true" aria-labelledby="finderTitle"><div class="band"><h2 id="finderTitle">Item search ${icon('spark', true)}</h2><div class="byline">${icon('box')}All accounts and games</div>${ic('closeFinder', 'x', 'Close')}</div>
    <div class="searchBar"><label class="slotFind">${icon('search')}<input type="search" id="itemQuery" aria-label="Search all slots" placeholder="Search slot names and notes" autocomplete="off" spellcheck="false"><kbd>Ctrl F</kbd></label>${scopeBox(true)}</div>
    <div id="totals" role="status"></div><div class="hitLabels hitLayout"><span>Account</span><span>Game</span><span>Slot</span><span>Notes</span><span></span></div><div id="hitList"></div>
    <div class="searchFoot"><span>${icon('edit')}Open a slot to view or edit it</span><span><kbd>↑</kbd><kbd>↓</kbd> Move <kbd>Enter</kbd> Open <kbd>Esc</kbd> Back</span></div></section>`
  openLayer(finder, closeFinder)
  const input = $('#itemQuery')
  input.value = from.value
  input.oninput = () => drawHits()
  drawHits()
  input.focus()
  input.select()
}

function closeFinder() {
  pickedHit = null
  hits = []
  closeLayer(finder)
}

document.addEventListener('change', event => {
  if (!event.target.matches('.allSlots')) return
  play('switch', event.target.checked ? 1.12 : .88)
  if (topLayer() === finder) closeFinder()
  else { event.target.checked = false; openFinder() }
})

function drawHits(keep = false) {
  const box = $('#hitList'), top = keep ? box.scrollTop : 0, text = $('#itemQuery').value.trim(), wanted = text.toLowerCase()
  hits = []
  if (wanted) for (const a of state.accounts) for (const g of gamesOf(a.id)) g.slots.forEach((s, i) => { if ((s.name + '\n' + s.note).toLowerCase().includes(wanted)) hits.push({a, g, s, i}) })

  $('#totals').innerHTML = icon('box') + `<h2>${text ? plural(hits.length, 'slot') : 'Find an item'}</h2><div class="rule"></div>` + (text ? `<span>${icon('users')}${plural(new Set(hits.map(h => h.a.id)).size, 'account')}</span><span>${icon('game')}${plural(new Set(hits.map(h => h.g.name.toLowerCase())).size, 'game')}</span>` : '')

  const marked = (value, short = false) => {
    const line = value.replace(/\s+/g, ' '), at = line.toLowerCase().indexOf(wanted)
    if (at < 0) return esc(line)
    const start = short && at > 28 ? at - 19 : 0
    return (start ? '…' : '') + esc(line.slice(start, at)) + '<mark>' + esc(line.slice(at, at + wanted.length)) + '</mark>' + esc(line.slice(at + wanted.length))
  }

  box.innerHTML = hits.map(({a, g, s, i}, k) => act('hit', `<span class="hitAccount"><b class="cut">${esc(nameOf(a))}</b><small class="cut">@${esc(shown(a))}</small></span><span class="hitGame">${icon('game')}<span class="cut">${esc(g.name)}</span></span><span class="hitSlot">${s.photos.length ? picture(s.photos[0]) : `<i>${icon('box')}</i>`}<span><b>${marked(s.name)}</b><small>Slot ${String(i + 1).padStart(2, '0')}</small></span></span><span class="hitNote" title="${esc(s.note)}">${marked(s.note || '—', true)}</span>${icon('right')}`, 'hitLayout hit', k, s.name)).join('') ||
    `<div class="noHits">${icon('search')}<h2>${text ? 'No slots found' : 'Search every slot'}</h2></div>`
  box.scrollTop = top
}

function openHit(k) {
  const hit = hits[k]
  if (!hit) return
  pickedHit = {a: hit.a.id, g: hit.g.id}
  editSlot(hit.s.id)
}

function finderKey(event) {
  const input = $('#itemQuery'), now = document.activeElement
  if (event.ctrlKey && event.key.toLowerCase() === 'f') { input.focus(); input.select() }
  else if (event.key === 'Enter' && now === input) openHit(0)
  else if (['ArrowDown', 'ArrowUp'].includes(event.key) && hits.length && (now === input || now.matches('.hit'))) {
    const next = (now === input ? -1 : Number(now.dataset.id)) + (event.key === 'ArrowDown' ? 1 : -1)
    if (next < 0) input.focus()
    else $('#hitList').children[Math.min(next, hits.length - 1)].focus()
    play('hover')
  }
  else return false
  event.preventDefault()
  return true
}
