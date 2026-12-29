'use strict'
// Every sound is made here, so there are no sound files.
let audio, loud, noise
const lastPlayed = {}

function startAudio() {
  if (audio) return audio
  audio = new AudioContext()
  const limit = audio.createDynamicsCompressor()
  loud = audio.createGain()
  loud.connect(limit).connect(audio.destination)
  setVolume()
  noise = audio.createBuffer(1, audio.sampleRate, audio.sampleRate)
  const data = noise.getChannelData(0)
  for (let i = 0; i < data.length; i++) data[i] = Math.random() * 2 - 1
  return audio
}

function setVolume() {
  if (loud) loud.gain.value = Math.max(0, Math.min(100, Number(setting('Interface', 'Sounds')) || 0)) / 100 * 1.1
}

/** A note that glides from one pitch to another. */
function note({from, to = from, time = .1, volume = .2, type = 'sine', delay = 0, attack = .004, bell = 0}, pitch) {
  const at = audio.currentTime + delay, gain = audio.createGain(), tone = audio.createOscillator()
  tone.type = type
  tone.frequency.setValueAtTime(from * pitch, at)
  if (to !== from) tone.frequency.exponentialRampToValueAtTime(to * pitch, at + time * .8)
  gain.gain.setValueAtTime(0.0001, at)
  gain.gain.exponentialRampToValueAtTime(volume, at + attack)
  gain.gain.exponentialRampToValueAtTime(0.0001, at + time)
  tone.connect(gain).connect(loud)
  tone.start(at)
  tone.stop(at + time + .02)
  if (bell) note({from: from * 2.76, to: to * 2.76, time: time * .5, volume: volume * bell, delay}, pitch)
}

/** Filtered noise that sweeps, like air moving. */
function swish({from, to, time = .2, volume = .2, width = 1.4, delay = 0}, pitch) {
  const at = audio.currentTime + delay, source = audio.createBufferSource(), filter = audio.createBiquadFilter(), gain = audio.createGain()
  source.buffer = noise
  source.loop = true
  filter.type = 'bandpass'
  filter.Q.value = width
  filter.frequency.setValueAtTime(from * pitch, at)
  filter.frequency.exponentialRampToValueAtTime(to * pitch, at + time)
  gain.gain.setValueAtTime(0.0001, at)
  gain.gain.exponentialRampToValueAtTime(volume, at + time * .35)
  gain.gain.exponentialRampToValueAtTime(0.0001, at + time)
  source.connect(filter).connect(gain).connect(loud)
  source.start(at, Math.random() * .5)
  source.stop(at + time + .02)
}

const sounds = {
  hover: p => note({from: 1650, to: 1900, time: .035, volume: .045}, p),
  press: p => { note({from: 620, to: 330, time: .085, volume: .2, type: 'triangle'}, p); swish({from: 3200, to: 1400, time: .03, volume: .07}, p) },
  switch: p => { note({from: 520, to: 760, time: .07, volume: .16, type: 'triangle'}, p); note({from: 980, time: .06, volume: .07, delay: .045}, p) },
  tick: p => note({from: 1250, to: 1050, time: .03, volume: .09, type: 'triangle'}, p),
  focus: p => note({from: 780, to: 1080, time: .08, volume: .07}, p),
  fold: p => { swish({from: 700, to: 1900, time: .13, volume: .13}, p); note({from: 420, to: 560, time: .08, volume: .08}, p) },
  slide: p => { swish({from: 650, to: 2300, time: .16, volume: .2}, p); note({from: 500, to: 700, time: .1, volume: .08, type: 'triangle'}, p) },
  open: p => swish({from: 320, to: 2600, time: .24, volume: .21}, p),
  pop: p => { note({from: 340, to: 860, time: .11, volume: .19}, p); note({from: 1320, time: .09, volume: .04, delay: .05}, p) },
  close: p => { swish({from: 2200, to: 340, time: .19, volume: .17}, p); note({from: 520, to: 260, time: .1, volume: .07}, p) },
  delete: p => { note({from: 300, to: 85, time: .19, volume: .26, type: 'triangle'}, p); swish({from: 1500, to: 260, time: .17, volume: .16, width: .8}, p) },
  theme: p => [523, 659, 784, 1047].forEach((from, i) => note({from, time: .42, volume: .085, delay: i * .06, bell: .25}, p)),
  sparkle: p => [1568, 2093, 2637].forEach((from, i) => note({from, time: .38, volume: .06, delay: i * .045, bell: .3}, p)),
  ok: p => { note({from: 659, time: .2, volume: .12, bell: .2}, p); note({from: 988, time: .34, volume: .12, delay: .085, bell: .2}, p) },
  info: p => note({from: 880, time: .32, volume: .11, bell: .25}, p),
  warn: p => [0, .12].forEach(delay => note({from: 740, to: 700, time: .13, volume: .11, delay, type: 'triangle'}, p)),
  bad: p => { note({from: 440, to: 415, time: .16, volume: .14, type: 'triangle'}, p); note({from: 311, to: 277, time: .28, volume: .14, delay: .12, type: 'triangle'}, p) }
}

function play(name, pitch = 1, delay = 0) {
  if (!Number(setting('Interface', 'Sounds'))) return
  if (delay) return void setTimeout(play, delay * 1000, name, pitch)
  const now = performance.now()
  if (now - (lastPlayed[name] ?? 0) < (name === 'hover' ? 70 : 40)) return
  lastPlayed[name] = now
  startAudio()
  if (audio.state === 'suspended') audio.resume()
  sounds[name](pitch * (.98 + Math.random() * .04))
}

// Sounds that belong to every button
const quiet = '.edge,[data-quiet]'
const makesHover = 'button,.dd,.account,.setting .slider,.scope'
let under = null, lastX = -1, lastY = -1

document.addEventListener('pointermove', event => {
  // Only when the mouse moved, not when a list moved under it.
  if (event.screenX === lastX && event.screenY === lastY) return
  lastX = event.screenX
  lastY = event.screenY
  const now = event.target.closest?.(makesHover) ?? null
  if (now === under) return
  under = now
  if (now && !now.disabled && !now.matches(quiet)) play('hover')
}, {passive: true})

document.addEventListener('focusin', event => {
  if (event.target.matches('input:not([type=checkbox],[type=range],[type=color],[type=file]),textarea') && !event.target.matches('.ddFind')) play('focus')
})
