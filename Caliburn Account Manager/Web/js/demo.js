'use strict'
// Made-up data for looking at the page in a normal browser. The app never loads this file.
const demoAccounts = [
  ['AstolfoRose', 'Astolfo', 'Main account, raids and events', '1 Main', 'running', 1, 2], ['RiderOfBlack', 'Rider', 'Trading and rare items', '1 Main', 'running', 1, 2], ['SakuraVault', 'Sakura', 'Stands and evolution items', '2 Storage', 'idle', 1, 1],
  ['LunaFarm_01', 'Luna', 'Daily quests and cash', '3 Farming', 'expired', 0, 0], ['MashiroVault', 'Mashiro', 'Spare arrows and discs', '2 Storage', 'idle', 0, 0], ['YukiFarm_02', 'Yuki', 'Leveling, second team', '3 Farming', 'running', 0, 2],
  ['KuroTrade', '', 'Event skins and cosmetics', '4 Trading', 'idle', 0, 3], ['HanaArchive', 'Hana', 'Backup storage', '2 Storage', 'unknown', 0, 0], ['SoraQuest', 'Sora', '', '1 Main', 'idle', 0, 0], ['ReiFarm_03', 'Rei', 'Boss drops', '3 Farming', 'idle', 0, 0], ['HaruVault', 'Haru', 'Accessories', '2 Storage', 'idle', 0, 0], ['RinSandbox', 'Rin', 'Testing', 'Default', 'idle', 0, 0]
].map(([user, alias, desc, group, status, fav, presence], i) => ({id: String(1000 + i), user, alias, desc, group, fav: !!fav, used: Date.now() - i * i * 3.1e7, aging: i > 9 ? .5 : -1, state: status, expired: status === 'expired', launching: null, presence: presence ? {type: presence, text: presence === 2 ? 'A Universal Time' : null, place: null, job: null} : null, hasPassword: i < 3, savedPlace: '', savedJob: '', keepCookie: false}))

const demoSettings = {
  General: {CheckForUpdates: 'true', AccountJoinDelay: '8', AsyncJoin: 'false', EnableMultiRbx: 'true', HideRbxAlert: 'false', CloseTrayRoblox: 'true', DisableAgingAlert: 'false', DisableImages: 'false', HideUsernames: 'false', SavePasswords: 'true', ServerRegionFormat: '<city>, <countryCode>', MaxRecentGames: '8', ShuffleJobId: 'false', ShuffleChoosesLowestServer: 'false', ShufflePageCount: '5', IPApiLink: 'http://ip-api.com/json/<ip>', WindowScale: '1.0', ScaleFonts: 'true', AutoCookieRefresh: 'true', AutoCloseLastProcess: 'true', ShowPresence: 'true', PresenceUpdateRate: '5', CheckSessions: 'true', ConfirmBatch: 'true', UnlockFPS: 'false', MaxFPSValue: '120', CustomClientSettings: '', SavedPlaceId: '5130598377', SavedJobId: '', SavedFollowUser: '', IsTeleport: 'false', UseOldJoin: 'false', Browser: 'builtin', Stealth: 'true', UseProxies: 'false', ProxyTimeout: '3000', ProxyTestLimit: '10', NopechaKey: '', NopechaAutoSolve: 'false', ShowGroups: 'true', Sort: 'manual'},
  Interface: {Theme: 'sakura', Sounds: '50', Animations: 'true', LoadingScreen: 'true', AlwaysOnTop: 'false', MinimizeAfterLaunch: 'false', ServerView: 'grid'}, Developer: {DevMode: 'false'},
  AccountControl: {StartOnLaunch: 'false', AutoMinimize: 'false', AutoCloseExcess: 'false', MaximumInstances: '0', AutoRelaunch: 'false', RelaunchDelay: '60', RelaunchPlaceId: '', RelaunchJobId: '', SyncSource: '1000', SyncTargets: '1001,1002', PersistenceFollow: 'false'},
  Watcher: {Enabled: 'false', ScanInterval: '6', ReadInterval: '250', ExitOnBeta: 'false', ExitIfNoConnection: 'false', NoConnectionTimeout: '60', VerifyDataModel: 'true', IgnoreExistingProcesses: 'true', CloseRbxMemory: 'false', MemoryLowValue: '200', CloseRbxWindowTitle: 'false', ExpectedWindowTitle: 'Roblox', SaveWindowPositions: 'false'}
}
Object.assign(demoSettings.Interface, JSON.parse(new URLSearchParams(location.search).get('interface') ?? '{}'))

const demoSlot = (name, note, photos = []) => ({id: uid(), name, note, photos})
const demoGames = {
  1000: [{id: 'g1', name: 'A Universal Time', place: '5130598377', note: 'Event stands stay here. Extra arrows go to SakuraVault.', slots: [demoSlot('Main loadout', 'Equipped for raids. Keep the spare blade here.', ['assets/Chibi.png', 'assets/Spark.png']), demoSlot('Event storage', '18 crystals saved for the next event.', ['assets/Spark.png']), demoSlot('Trade offers', 'Fox mask is for Rider.'), demoSlot('Consumables', '6 potions left.')]}, {id: 'g2', name: 'Blox Fruits', place: '2753915549', note: '', slots: [demoSlot('Fruit storage', 'Light, ice and flame')]}],
  1002: [{id: 'g3', name: 'A Universal Time', place: '5130598377', note: '', slots: [demoSlot('Crafting', '12 crystals for the next upgrade.')]}]
}
const vip = code => `https://www.roblox.com/games/5130598377/x?privateServerLinkCode=${code}`
const demoPlaces = {recent: [{placeId: 5130598377, name: 'A Universal Time'}, {placeId: 2753915549, name: 'Blox Fruits'}], checking: [], favorites: [{id: 'f1', placeId: 13772394625, name: 'Blade Ball'},
  {id: 'f2', placeId: 5130598377, name: 'Raid night', game: 'A Universal Time', server: vip('111'), state: 'active', looked: Date.now() - 240000}, {id: 'f3', placeId: 5130598377, name: 'Trading', game: 'A Universal Time', server: vip('222'), state: 'inactive', looked: Date.now() - 240000},
  {id: 'f4', placeId: 5130598377, name: 'Raids with friends', game: 'A Universal Time', server: vip('111'), state: 'active', twin: 'Raid night', looked: Date.now() - 7200000}, {id: 'f5', placeId: 2753915549, name: 'Sea farm', game: 'Blox Fruits', server: 'https://www.roblox.com/share?code=abc&type=Server', state: 'invalid', looked: Date.now() - 9e7}, {id: 'f6', placeId: 2753915549, name: 'Second sea', game: 'Blox Fruits', server: 'https://www.roblox.com/share?code=def&type=Server'}]}
const demoServers = Array.from({length: 140}, (_, i) => ({id: 'server-' + i, type: i < 2 ? 'Private' : 'Public', name: i < 2 ? 'Raid server' : null, playing: 1 + i * 7 % 24, maxPlayers: 24, ping: 40 + i * 13 % 160, fps: 60, region: null, job: 'job-' + i}))
const demoPush = (event, data) => receive({event, data})

async function demo(op, a) {
  await wait(op.startsWith('start.') ? 60 : 160)
  const find = id => demoAccounts.find(x => x.id === id)
  switch (op) {
    case 'start.settings': return {version: '4.0.1', settings: structuredClone(demoSettings), theme: {AccountsBG: '#1E141F', AccountsFG: '#FFF8FB', ButtonsBG: '#2B202C', ButtonsFG: '#FFF8FB', ButtonsBC: '#FF95B9', ButtonStyle: 'Flat', FormsBG: '#120C14', FormsFG: '#FFF8FB', DarkTopBar: 'False', ShowHeaders: 'True', TextBoxesBG: '#110C15', TextBoxesFG: '#FFFFFF', TextBoxesBC: '#4A3341', LabelsBC: '#211721', LabelsFC: '#CEBECD', LabelsTransparent: 'True', LightImages: 'True'}, places: demoPlaces, games: demoGames, startup: false, multi: {active: true, blocker: new URLSearchParams(location.search).get('blocker') ?? ''}}
    case 'start.accounts': return {state: 'ready', password: false, accounts: structuredClone(demoAccounts)}
    case 'browsers': return {current: 'builtin', list: [{id: 'builtin', name: 'Built-in', note: 'Nothing to download', ready: true}, {id: 'firefox:firefox', name: 'Mozilla Firefox', note: 'Installed', ready: true}, {id: 'installed:msedge', name: 'Microsoft Edge', note: 'Installed', ready: true, extras: true}, {id: 'installed:launcher', name: 'Opera GX', note: 'Installed', ready: true, extras: true}, {id: 'chromium', name: 'Chromium', note: 'Downloads about 150 MB', extras: true}, {id: 'cefsharp', name: 'CefSharp', note: 'Downloads about 170 MB'}]}
    case 'browsers.pick': if (['chromium', 'cefsharp'].includes(a.id)) { for (let i = 0; i <= 10; i++) { demoPush('browser', {id: a.id, name: a.id, share: i / 10}); await wait(200) } demoPush('browser', {id: a.id, name: a.id, share: 1, done: true}) } return
    case 'accounts.edit': for (const id of a.ids) Object.assign(find(id), a.values); demoPush('accounts', {changed: a.ids.map(id => ({...find(id)}))}); return
    case 'accounts.remove': for (const id of a.ids) demoAccounts.splice(demoAccounts.indexOf(find(id)), 1); demoPush('accounts', {all: structuredClone(demoAccounts)}); return
    case 'accounts.move': { const moving = a.ids.map(find), rest = demoAccounts.filter(x => !moving.includes(x)), at = a.target ? rest.indexOf(find(a.target)) + (a.after ? 1 : 0) : rest.length; if (a.group) moving.forEach(x => { x.group = a.group }); rest.splice(at, 0, ...moving); demoAccounts.splice(0, demoAccounts.length, ...rest); demoPush('accounts', {all: structuredClone(demoAccounts)}); return }
    case 'accounts.addCookies': demoAccounts.push({...demoAccounts[8], id: uid(), user: 'NewAccount' + demoAccounts.length, alias: ''}); demoPush('accounts', {all: structuredClone(demoAccounts)}); return {added: ['NewAccount'], failed: 0}
    case 'launch': {
      for (let i = 0; i < a.ids.length; i++) { const x = find(a.ids[i]); x.launching = 'starting'; demoPush('accounts', {changed: [{...x}]}); demoPush('launch', {done: i, total: a.ids.length, id: x.id, user: x.user}); await wait(900); x.launching = null; x.state = 'running'; demoPush('accounts', {changed: [{...x}]}) }
      demoPush('launch', {finished: true}); return {started: a.ids.length, failed: [], stopped: false}
    }
    case 'players.windows': return demoAccounts.filter(x => x.state === 'running').length
    case 'players.closeAll': { const open = demoAccounts.filter(x => x.state === 'running'); for (const x of open) x.state = 'idle'; demoPush('accounts', {changed: structuredClone(open)}); return {windows: open.length, left: 1, still: 0} }
    case 'players': for (const id of a.ids) if (a.do === 'close') { find(id).state = 'idle'; demoPush('accounts', {changed: [{...find(id)}]}) } return a.ids.length || 3
    case 'servers.list': for (let i = 0; i < 140; i += 20) { demoPush('servers', {place: a.place, add: demoServers.slice(i, i + 20)}); await wait(150) } return {count: 140}
    case 'servers.find': return demoServers[7]
    case 'servers.regions': for (const id of a.ids) { const s = demoServers.find(x => x.id === id); s.region = ['Frankfurt, DE', 'Ashburn, US', 'Singapore, SG'][id.length * id.charCodeAt(id.length - 1) % 3]; demoPush('servers', {update: [{...s}]}); await wait(60) } return
    case 'places.search': return {games: ['Blox Fruits', 'Blade Ball', 'A Universal Time', 'Brookhaven RP', 'Pet Simulator', 'Tower of Hell', 'Arsenal', 'Doors'].filter(n => n.toLowerCase().includes(a.term.toLowerCase())).map((name, i) => ({placeId: 100 + i, name, playing: 90000 >> i, likes: 95 - i})), next: null}
    case 'places.universe': return '1720936166'
    case 'places.inside': return [{placeId: 5130598377, name: 'A Universal Time'}, {placeId: 6846458508, name: 'Raids'}]
    case 'favorites.add': { const p = {id: uid(), placeId: Number(placeIn(a.place)), name: a.name || 'New favorite', server: a.job || undefined, state: a.job && 'active', looked: Date.now()}; demoPlaces.favorites.push(p); demoPush('places', structuredClone(demoPlaces)); return p }
    case 'favorites.rename': demoPlaces.favorites.find(p => p.id === a.id).name = a.name; demoPush('places', structuredClone(demoPlaces)); return
    case 'favorites.check': {
      const some = demoPlaces.favorites.filter(p => p.server && (!a.ids || a.ids.includes(p.id)) && (a.again || !p.looked))
      demoPlaces.checking = some.map(p => p.id); if (some.length) demoPush('places', structuredClone(demoPlaces))
      for (const p of some) { await wait(500); p.state ??= 'active'; p.looked = Date.now(); demoPlaces.checking.shift(); demoPush('places', structuredClone(demoPlaces)) }
      return {looked: some.length, failed: 0}
    }
    case 'favorites.remove': demoPlaces.favorites.splice(demoPlaces.favorites.findIndex(p => p.id === a.id), 1); demoPush('places', structuredClone(demoPlaces)); return
    case 'outfits': return ['Default', 'Pink knight', 'Winter', 'Maid'].map((name, i) => ({id: String(i), name, icon: null}))
    case 'avatar.wear': return [{id: '1000', item: {id: '1', name: 'Pink ribbon', price: 45, icon: null}}, {id: '1000', item: {id: '2', name: 'Knight cape', price: null, icon: null}}]
    case 'me.info': return {robux: 1204, pin: false}
    case 'me.privacy': return {value: 'Friends', options: ['All', 'FriendsAndFollowing', 'Friends', 'NoOne']}
    case 'me.enterCode': return {device: 'Windows, Chrome', location: 'Berlin, Germany'}
    case 'clipboard.code': return ''
    case 'browsers.manual': return {inside: 'chrome-win', folder: 'C:\\Caliburn\\Browsers\\Chromium'}
    case 'store.photo': return 'data:image/png;base64,' + a.data
    case 'control.sources': return [{id: '1000'}]
    case 'control.join': return {started: 2, failed: []}
    case 'accounts.copy': return a.ids.length
    case 'version': return 'version-0123456789abcdef'
    case 'update.check': return null
    case 'login': await wait(800); return 'NewAccount'
    case 'theme.reset': return (await demo('start.settings')).theme
    case 'accounts.fields': return [{name: 'Favorite', value: 'true'}]
  }
}
