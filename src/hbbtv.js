// Das Nötigste eines HbbTV-Fernsehers, vor jeder Seite ausgeführt.
(() => {
  const keys = {
    VK_RED: 403, VK_GREEN: 404, VK_YELLOW: 405, VK_BLUE: 406,
    VK_LEFT: 37, VK_UP: 38, VK_RIGHT: 39, VK_DOWN: 40, VK_ENTER: 13,
    VK_BACK: 461, VK_BACK_SPACE: 8, VK_PLAY: 415, VK_PAUSE: 19, VK_PLAY_PAUSE: 402,
    VK_STOP: 413, VK_FAST_FWD: 417, VK_REWIND: 412, VK_INFO: 457,
  };
  for (let n = 0; n <= 9; n++) keys['VK_' + n] = 48 + n;
  Object.assign(window, keys);
  window.KeyEvent = Object.assign(window.KeyEvent || {}, keys);

  // Hinter diesen Feldern liegt beim Fernseher das laufende Bild. Chromium malt sonst
  // „Plug-in wird nicht unterstützt“ darüber.
  // Dasselbe gilt für Videos: Die spielt der Player dahinter ab.
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(
    'object[type^="video/"], object[type^="audio/"], object[type="application/dash+xml"], ' +
    'object[type*="mpegurl"], object[type^="application/oipf"] { visibility: hidden !important }\n' +
    // Beim Fernseher stanzt ein laufendes Video ein Loch in alles, was darunter liegt.
    ':root[data-ap-hole], :root[data-ap-hole] body, [data-ap-hole] { background: transparent !important }');
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];

  const host = window.chrome && window.chrome.webview;
  const tell = (message) => host && host.postMessage(JSON.stringify(message));
  const close = () => tell({ do: 'close' });
  const nothing = () => {};
  const list = (items) => Object.assign(items, { item: (i) => items[i] ?? null });

  // Die Kennung im Sendesignal kennen wir nicht, nur den Namen.
  const channel = {
    name: __CHANNEL__, ccid: 'ccid:ambiplayer', channelType: 0, idType: 12,
    onid: 0, tsid: 0, sid: 0, nid: 0,
  };

  const application = {
    show: nothing, hide: nothing, activateInput: nothing, deactivateInput: nothing,
    destroyApplication: close,
    createApplication(url) {
      location.href = new URL(url, location.href).href;
      return application;
    },
    getFreeMem: () => 100000000,
    privateData: {
      currentChannel: channel,
      getFreeMem: () => 100000000,
      keyset: {
        RED: 0x1, GREEN: 0x2, YELLOW: 0x4, BLUE: 0x8, NAVIGATION: 0x10, VCR: 0x20,
        SCROLL: 0x40, INFO: 0x80, NUMERIC: 0x100, ALPHA: 0x200, OTHER: 0x400,
        value: 0,
        setValue(value) { this.value = value; return value; },
      },
    },
  };

  // Die Seiten legen <object>-Elemente an und rufen darauf sofort Funktionen auf,
  // deshalb hängen diese am Prototyp.
  const prototype = window.HTMLObjectElement && window.HTMLObjectElement.prototype;
  if (prototype) {
    const method = (name, fn) => { if (!(name in prototype)) prototype[name] = fn; };
    const value = (name, get) => {
      if (name in prototype) return;
      const own = Symbol(name);
      Object.defineProperty(prototype, name, {
        configurable: true,
        get() { return own in this ? this[own] : get(); },
        set(v) { this[own] = v; },
      });
    };
    // Ein <object> mit Video bekommt die Funktionen eines Fernsehers; was es abspielen
    // soll, geht an den Player, und dessen Stand kommt über __apMedia zurück.
    const isMedia = (element) => {
      const type = (element.getAttribute('type') || '').toLowerCase();
      return type !== 'video/broadcast' && /^(video|audio)\/|dash\+xml|mpegurl/.test(type);
    };
    const states = new WeakMap();
    const media = (element) => {
      if (!states.has(element)) states.set(element, { state: 0, position: 0, length: 0, speed: 0 });
      return states.get(element);
    };
    let current = null;
    let playing = '';
    const emit = (element, name, argument) => {
      try {
        const handler = element['on' + name];
        if (typeof handler === 'function') handler.call(element, argument);
      } catch (error) {
        console.error(error);
      }
      element.dispatchEvent(new Event(name));
    };
    const change = (element, state) => {
      const now = media(element);
      if (now.state === state) return;
      now.state = state;
      now.speed = state === 1 ? 1 : 0;
      emit(element, 'PlayStateChange');
    };
    let holes = [];
    const punch = (element) => {
      for (const covered of holes) covered.removeAttribute('data-ap-hole');
      holes = [];
      for (let above = element && element.parentElement; above; above = above.parentElement) {
        above.setAttribute('data-ap-hole', '');
        holes.push(above);
      }
    };
    const leave = () => {
      punch(null);
      if (!current) return;
      const element = current;
      current = null;
      tell({ do: 'stop' });
      media(element).position = 0;
      change(element, 0);
    };
    method('play', function (speed = 1) {
      if (!isMedia(this) || !this.data) return false;
      if (speed === 0) {
        if (current === this) tell({ do: 'pause' });
      } else if (current === this && playing === this.data && media(this).state !== 5) {
        tell({ do: 'resume' });
      } else {
        current = this;
        playing = this.data;
        media(this).position = 0;
        punch(this);
        change(this, 3);
        tell({ do: 'play', url: playing });
      }
      return true;
    });
    method('seek', function (ms) {
      if (current !== this) return false;
      tell({ do: 'seek', ms });
      return true;
    });
    window.__apMedia = (state, position, length) => {
      if (!current) return;
      const now = media(current);
      now.position = position;
      now.length = length;
      change(current, state);
      if (state === 1) emit(current, 'PlayPositionChanged', position);
    };
    // Verschwindet das Video mit der Seite oder aus ihr, ist es auch zu Ende.
    setInterval(() => { if (current && !current.isConnected) leave(); }, 500);
    addEventListener('pagehide', leave);
    for (const [name, key] of [['playPosition', 'position'], ['playTime', 'length'], ['speed', 'speed']]) {
      if (!(name in prototype)) {
        Object.defineProperty(prototype, name, { configurable: true, get() { return media(this)[key]; } });
      }
    }
    const broadcast = Symbol('playState');
    Object.defineProperty(prototype, 'playState', {
      configurable: true,
      get() {
        if (isMedia(this)) return media(this).state;
        return broadcast in this ? this[broadcast] : 2;
      },
      set(value) { this[broadcast] = value; },
    });

    method('getOwnerApplication', () => application);
    method('bindToCurrentChannel', function () { this.playState = 2; return channel; });
    method('createChannelObject', () => channel);
    method('getChannelConfig', () => ({
      currentChannel: channel,
      channelList: Object.assign(list([channel]), { getChannelByTriplet: () => channel }),
    }));
    for (const name of ['setChannel', 'nextChannel', 'prevChannel', 'release', 'setVolume',
      'setFullScreen', 'selectComponent', 'unselectComponent',
      'addStreamEventListener', 'removeStreamEventListener']) method(name, nothing);
    method('stop', function () {
      if (!isMedia(this)) this.playState = 3;
      else if (current === this) leave();
      return true;
    });
    method('getComponents', () => list([]));
    method('getCurrentActiveComponents', () => list([]));
    method('hasCapability', () => false);
    value('currentChannel', () => channel);
    value('programmes', () => list([]));
    value('configuration', () => ({
      preferredAudioLanguage: 'deu', preferredSubtitleLanguage: 'deu', countryId: 'DEU',
    }));
    value('localSystem', () => ({ deviceID: '', modelName: 'AmbiPlayer', vendorName: 'AmbiPlayer' }));
  }

  const press = (code) => {
    const target = document.activeElement || document.body || document.documentElement;
    for (const type of ['keydown', 'keyup']) {
      target.dispatchEvent(new KeyboardEvent(type, {
        keyCode: code, which: code, bubbles: true, cancelable: true,
      }));
    }
  };
  window.__apKey = press;
})();
