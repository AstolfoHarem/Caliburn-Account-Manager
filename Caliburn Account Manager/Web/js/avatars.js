'use strict'
// Outfits of any user, and putting an avatar on
const avatars = {user: '', outfits: null, json: ''}

function openAvatars() {
  const accounts = targets()
  if (!accounts.length) throw new Error('Pick an account first')
  openSheet('avatars', 'Avatar', `${icon('users')}<span class="cut">${esc(accounts.map(shown).join(', '))}</span>`, '<div class="sheetPane" id="avatarPane"></div>')
  avatars.user ||= accounts[0].user
  drawAvatars()
}

function drawAvatars() {
  const box = $('#avatarPane')
  if (!box) return
  box.innerHTML = `<div class="lineBar"><label class="slotFind flex" style="height:38px;max-width:none">${icon('search')}<input id="outfitUser" type="search" placeholder="Username or ID" value="${esc(avatars.user)}" spellcheck="false"></label>${btn('loadOutfits', 'Show outfits', 'shirt', 'pink')}${btn('copyAvatar', 'Copy own avatar', 'copy')}${btn('wearJson', 'Wear JSON', 'code')}</div>` +
    (avatars.outfits ? avatars.outfits.length ? `<div class="gameCards">${avatars.outfits.map((o, i) => `<div class="outfit in" style="animation-delay:${Math.min(i, 14) * .025}s"><div class="pic">${o.icon ? `<img src="${esc(o.icon)}" alt="" loading="lazy">` : icon('shirt')}</div><div class="info"><b class="cut" title="${esc(o.name)}">${esc(o.name)}</b></div><div class="do">${btn('wearOutfit', 'Wear', 'shirt', 'pink', o.id)}${btn('copyOutfit', 'JSON', 'copy', '', o.id)}</div></div>`).join('')}</div>` : `<div class="blank">${icon('shirt')}No outfits</div>` : '')
  const input = $('#outfitUser')
  input.oninput = () => { avatars.user = input.value.trim() }
  input.onkeydown = event => { if (event.key === 'Enter') press('loadOutfits') }
}

async function loadOutfits() {
  if (!avatars.user) { $('#outfitUser').focus(); throw new Error('Enter a username') }
  avatars.outfits = await call('outfits', {user: avatars.user})
  drawAvatars()
}

async function wear(values) {
  const accounts = targets().filter(a => !a.expired)
  if (!accounts.length) throw new Error('Log in again first')
  const missing = await call('avatar.wear', {ids: accounts.map(a => a.id), ...values})
  if (!missing.length) return toast('ok', 'Avatar changed')
  toast('warn', plural(missing.length, 'item') + ' missing')
  setTimeout(showMissing, 200, missing)
}

function wearJson() {
  modal({title: 'Wear avatar JSON', tag: plural(targets().length, 'account'), size: 'wide', submit: 'Wear', body: area('Avatar JSON', 'json', avatars.json, {required: true, max: 200000, cls: 'code tall'}), onSubmit: values => { avatars.json = values.json; return wear(values) }})
}

function showMissing(missing) {
  modal({
    title: 'Missing items', tag: 'Avatar', size: 'wide',
    body: missing.map(({id, item}) => `<div class="listitem">${item.icon ? `<img src="${esc(item.icon)}" alt="" width="42" height="42" style="border-radius:9px">` : icon('shirt')}<span class="flex"><strong class="cut">${esc(item.name)}</strong><small>@${esc(shown(account(id)))} · ${item.price == null ? 'Not for sale' : item.price ? item.price.toLocaleString('en') + ' Robux' : 'Free'}</small></span>${ic('itemPage', 'link', 'Open its page', item.id)}${item.price != null ? act('buyItem', item.price ? 'Buy' : 'Get', 'btn', id + ',' + item.id) : ''}</div>`).join('')
  })
}
