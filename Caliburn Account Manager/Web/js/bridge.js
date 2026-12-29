'use strict'
// Talks to the app. Opened in a normal browser there is no app, so js/demo.js answers with made-up data instead.
const app = window.chrome?.webview
const waiting = new Map()
const listeners = {}
let lastCall = 0

/** Asks the app for something. Rejects with a message the user can read. */
function call(op, args = {}) {
  return new Promise((resolve, reject) => {
    const id = ++lastCall
    waiting.set(id, {resolve, reject})
    if (app) app.postMessage({id, op, args})
    else demoReady.then(() => demo(op, args)).then(result => receive({id, ok: true, result}), error => receive({id, ok: false, error: error.message}))
  })
}

/** Runs work for every event of this name the app sends. */
function on(event, work) {
  (listeners[event] ??= []).push(work)
}

function receive(message) {
  if (message.event) return (listeners[message.event] ?? []).forEach(work => work(message.data))
  const call = waiting.get(message.id)
  waiting.delete(message.id)
  if (message.ok) call?.resolve(message.result)
  else call?.reject(new Error(message.error ?? ''))
}

app?.addEventListener('message', event => receive(event.data))

const demoReady = app ? null : new Promise(done => addEventListener('DOMContentLoaded', () => {
  const script = document.createElement('script')
  script.src = 'js/demo.js'
  script.onload = done
  document.head.append(script)
}))

const photoUrl = name => name.startsWith('data:') || name.startsWith('assets/') ? name : 'https://photos.example/' + encodeURIComponent(name)
