'use strict'
// The loading screen. The bar only moves with work that is really done.
const loading = {
  goal: 0, shown: 0, at: 0, running: false,
  stages: [['spark', 'Starting Caliburn…'], ['gear', 'Restoring settings…'], ['heart', 'Loading artwork…'], ['bolt', 'Building interface…'], ['spark', 'Ready']]
}

const loadLeft = 24, loadWidth = 432

function showLoading() {
  for (let i = 1; i <= 4; i++) {
    const gem = Object.assign(document.createElement('i'), {className: 'gem'})
    gem.style.left = loadLeft + loadWidth * i / 4 + 'px'
    $('#loading').append(gem)
  }
  $('#loading').hidden = false
  loadStage(0)
  loading.running = true
  let last = performance.now()
  requestAnimationFrame(function step(now) {
    if (!loading.running) return
    const time = Math.min(.1, (now - last) / 1000)
    last = now
    if (loading.shown < loading.goal) loading.shown = Math.min(loading.goal, loading.shown + time * (.35 + loading.goal - loading.shown))
    drawLoading()
    requestAnimationFrame(step)
  })
}

function loadStage(i) {
  const [name, text] = loading.stages[i]
  $('#loadIcon').innerHTML = icon(name, true)
  $('#loadText').textContent = text
  animate($('#loadIcon'), 'jump')
  animate($('#loadText'), 'jump')
}

function drawLoading() {
  const share = loading.shown
  $('#fill').style.width = share * 100 + '%'
  $('#tip').style.left = loadLeft + loadWidth * share + 'px'
  $('#loadNumber').innerHTML = Math.floor(share * 100 + .001) + '<small>%</small>'

  while (loading.at < 4 && share >= (loading.at + 1) / 4 - .0001) {
    const i = ++loading.at
    $$('#loading .gem')[i - 1].classList.add('lit')
    animate($('#tip'), 'swell')
    sparkle(loadLeft + loadWidth * i / 4, 232)
    play('sparkle', .875 + i * .125)
    loadStage(i)
  }
}

function sparkle(x, y) {
  if (document.body.classList.contains('still')) return
  const add = (cls, left, top) => {
    const spark = Object.assign(document.createElement('img'), {src: 'assets/Spark.png', className: cls, alt: ''})
    spark.style.left = left + 'px'
    spark.style.top = top + 'px'
    spark.addEventListener('animationend', () => spark.remove())
    $('#loading').append(spark)
    return spark
  }
  add('flash', x, y)
  for (let i = 0; i < 6; i++) {
    const angle = Math.PI * 2 * i / 6 + .4, bit = add('bit', x, y)
    bit.style.setProperty('--bx', Math.cos(angle) * 36 + 'px')
    bit.style.setProperty('--by', Math.sin(angle) * 26 + 'px')
  }
}

const reached = share => new Promise(done => {
  loading.goal = Math.max(loading.goal, share)
  ;(function look() { !loading.running || loading.shown >= share ? done() : requestAnimationFrame(look) })()
})

function loadPicture(url) {
  return new Promise((done, failed) => {
    const image = new Image()
    image.onload = () => image.decode().then(done, done)
    image.onerror = () => failed(new Error('A file is missing: ' + url))
    image.src = url
  })
}

async function start() {
  try {
    // The card needs its own picture and fonts before it can show.
    const settings = call('start.settings')
    await Promise.all([document.fonts.load('600 16px Outfit'), document.fonts.load('700 20px Exo'), loadPicture('assets/Spark.png')])
    const first = await settings
    state.settings = first.settings
    state.multi = first.multi
    state.theme = first.theme
    const show = isOn('Interface', 'LoadingScreen')
    applyLook()

    if (show) {
      await loadPicture(`assets/${document.body.classList.contains('night') ? 'Midnight' : 'Sakura'}-Base.png`)
      showLoading()
      await reached(.25)
    }

    state.places = first.places
    state.version = first.version
    state.mode = 'Place'
    state.place = setting('General', 'SavedPlaceId')
    state.target = setting('General', 'SavedJobId')
    if (state.target) state.mode = /^VIP:|privateServerLinkCode/i.test(state.target) ? 'Private server' : 'Job ID'
    state.games = first.games
    settingsView.startup = first.startup
    loadBrowsers()
    if (show) await reached(.5)

    const art = ['Chibi', 'Chibi-Clear', 'Sakura-Banner', 'Midnight-Banner', 'Ribbons', 'Midnight']
    let done = 0
    await Promise.all(art.map(name => loadPicture(`assets/${name}.png`).then(() => { loading.goal = Math.max(loading.goal, .5 + .25 * ++done / art.length) })))
    if (show) await reached(.75)

    const door = await call('start.accounts')
    state.locked = door.password || door.state === 'locked'
    openDoor(door)
    drawAll()
    loading.goal = .92
    await wait(0)
    if (show) {
      await reached(1)
      await wait(500)
      play('sparkle', 1.5)
      $('#loading').classList.add('leaving')
      play('close')
      await wait(240)
    }

    loading.running = false
    $('#loading').remove()
    await setMode('full')
    openShell()
    if (door.state === 'locked') setTimeout(askPassword, 450, door)
    if (door.state === 'broken') setTimeout(askBackup, 450, door)
    if (first.gamesBroken) toast('warn', 'The game storage could not be read. A copy was kept as games.json.bak')
    if (first.updated) toast('ok', 'Updated to ' + first.version)
    await call('start.ready')
    if (isOn('AccountControl', 'StartOnLaunch') && door.state === 'ready') setTimeout(openControl, 700, 'Windows')
  } catch (error) {
    // Never leave a loading screen that waits for nothing.
    call('log', {text: String(error?.stack ?? error)}).catch(() => {})
    if (!$('#loading') || $('#loading').hidden) { await setMode('full').catch(() => {}); $('#loading')?.removeAttribute('hidden') }
    $('#loading')?.classList.add('broken')
    if ($('#loadText')) $('#loadText').textContent = error?.message || 'Caliburn could not start'
    if ($('#loading') && !$('#loadRetry')) { $('#loading').insertAdjacentHTML('beforeend', '<button class="btn pink" id="loadRetry">Try again</button>'); $('#loadRetry').onclick = () => location.reload() }
    play('bad')
  }
}

/** Changes the size of the real window and waits until the page has it. */
async function setMode(mode) {
  const width = innerWidth
  await call('window.mode', {mode})
  for (let i = 0; i < 30 && innerWidth === width && app; i++) await wait(16)
  await new Promise(requestAnimationFrame)
}

function openShell() {
  $('#shell').hidden = false
  animate($('#shell'), 'entering')
  play('open')
  play('pop', 1, .15)
  slidePills(document, true)
}

async function showPill() {
  if (!$('#pill').hidden) return
  closeMenu(true)
  play('close')
  $('#shell').classList.add('leaving')
  await wait(190)
  $('#shell').hidden = true
  $('#shell').classList.remove('leaving')
  document.body.classList.add('small')
  await setMode('pill')
  drawHeader()
  $('#pill').hidden = false
  play('pop', 1.2)
}

async function leavePill() {
  if ($('#pill').hidden) return
  $('#pill').hidden = true
  document.body.classList.remove('small')
  await setMode('full')
  drawAll()
  openShell()
}

let leaving = false
async function leaveApp() {
  if (leaving) return
  leaving = true
  play('close')
  for (const part of [$('#shell'), $('#pill'), ...$$('.layer')]) part.classList.add('leaving')
  await wait(210)
  call('window.exit')
}
