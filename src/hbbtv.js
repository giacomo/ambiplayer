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
    'object[type*="mpegurl"], object[type^="application/oipf"], [data-ap-media] ' +
    '{ visibility: hidden !important }\n' +
    // Beim Fernseher stanzt ein laufendes Video ein Loch in alles, was darunter liegt.
    ':root[data-ap-hole], :root[data-ap-hole] body, [data-ap-hole] { background: transparent !important }\n' +
    '[data-ap-under] { opacity: 0 !important }');
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];

  const host = window.chrome && window.chrome.webview;
  const tell = (message) => host && host.postMessage(JSON.stringify(message));
  const close = () => tell({ do: 'close' });
  const nothing = () => {};
  const list = (items) => Object.assign(items, { item: (i) => items[i] ?? null });

  // Welche Tasten die Seite haben will, muss der Player wissen. Jedes neue Dokument fängt
  // ohne welche an.
  let wanted = 0;
  const want = (mask) => tell({ do: 'keys', mask: (wanted = Number(mask) || 0) });
  if (window === window.top) want(0);

  // Die Kennung aus dem Sendesignal kennt nur die Playlist, sonst bleibt sie 0.
  const [onid, tsid, sid] = __TRIPLET__;
  const channel = {
    name: __CHANNEL__, ccid: 'ccid:ambiplayer', channelType: 0, idType: 12,
    // Die Konstanten eines Channel-Objekts. Seiten sortieren danach Fernsehen und Radio aus.
    TYPE_TV: 0, TYPE_RADIO: 1, TYPE_OTHER: 2,
    onid, tsid, sid, nid: onid,
  };

  const application = {
    show: nothing, hide: nothing, activateInput: nothing, deactivateInput: nothing,
    destroyApplication: close,
    // `dvb://current.ait/…` nennt eine Anwendung aus dem Sendesignal, und das gibt es hier
    // nicht. Wie ein Fernseher, der sie nicht findet, antworten wir mit null: Die Seite nimmt
    // dann die Web-Adresse. Sonst hielte sie den Wechsel für gelungen und beendete sich.
    createApplication(url) {
      const target = URL.parse(url, location.href);
      if (!target || !/^https?:$/.test(target.protocol)) return null;
      location.href = target.href;
      return application;
    },
    getFreeMem: () => 100000000,
    privateData: {
      currentChannel: channel,
      getFreeMem: () => 100000000,
      keyset: {
        RED: 0x1, GREEN: 0x2, YELLOW: 0x4, BLUE: 0x8, NAVIGATION: 0x10, VCR: 0x20,
        SCROLL: 0x40, INFO: 0x80, NUMERIC: 0x100, ALPHA: 0x200, OTHER: 0x400,
        get value() { return wanted; },
        set value(mask) { want(mask); },
        setValue(value) { want(value); return value; },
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
        if (hosted) drop(hosted);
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
    // Neuere Seiten spielen über <video>. Sendungen im DASH- oder HLS-Format gehen an den
    // Player. Intro und Werbung bleiben in der Seite, weil sie nur dort richtig über dem
    // übrigen Inhalt liegen; der Sender hält solange an.
    const element5 = window.HTMLMediaElement && window.HTMLMediaElement.prototype;
    const taken = new WeakMap();
    let hosted = null;
    const native = element5 && { play: element5.play, pause: element5.pause, load: element5.load,
      canPlayType: element5.canPlayType };
    // Eigene Ereignisse; die echten des Elements erfährt die Seite nicht.
    const send = (element, name) => element.dispatchEvent(new Event(name));
    // Unter so einem Video kann das halbe Menü liegen, nicht nur die Rahmen darum. Der
    // Fernseher verdeckt das mit dem Bild; hier liegt das Bild hinter der ganzen Seite,
    // deshalb wird ausgeblendet, was die Seite darunter zeichnet.
    let sunk = [];
    const raise = () => {
      for (const [element, mark] of sunk) element.removeAttribute(mark);
      sunk = [];
    };
    // Stapelebene eines Elements; null, wenn es nicht positioniert ist.
    const level = (element) => {
      const style = getComputedStyle(element);
      return style.position === 'static' ? null : Number.parseInt(style.zIndex, 10);
    };
    const sink = (video) => {
      raise();
      const frame = video.getBoundingClientRect();
      const covered = (element) => {
        const box = element.getBoundingClientRect();
        const width = Math.min(box.right, frame.right) - Math.max(box.left, frame.left);
        const height = Math.min(box.bottom, frame.bottom) - Math.max(box.top, frame.top);
        return width > 0 && height > 0 ? (width * height) / (box.width * box.height) : 0;
      };
      const mark = (element, name) => {
        element.setAttribute(name, '');
        sunk.push([element, name]);
      };
      // Liefert, ob in diesem Nachbarn etwas über dem Video liegt.
      const search = (element, beside, rank) => {
        const z = level(element);
        if (z !== null) {
          const own = z || 0;
          const later = beside.compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING;
          if (own > rank || (own === rank && later)) return true;
        }
        // Mit eigener Stapelebene bleibt auch alles darin unter dem Video.
        const closed = z !== null && !Number.isNaN(z);
        const over = !closed && [...element.children].map((child) => search(child, beside, rank))
          .includes(true);
        const share = covered(element);
        if (share > 0) mark(element, !over && share > 0.5 ? 'data-ap-under' : 'data-ap-hole');
        return over;
      };
      let rank = -0.5;
      for (let at = video; at.parentElement; at = at.parentElement) {
        const z = level(at);
        if (z !== null) {
          if (!Number.isNaN(z)) rank = z;
          else if (rank < 0) rank = 0;
        }
        for (const other of at.parentElement.children) {
          if (other !== at && other.tagName !== 'HEAD') search(other, at, rank);
        }
      }
    };
    const sourceOf = (element) => {
      const raw = element.getAttribute('src') || element.querySelector('source[src]')?.getAttribute('src');
      if (!raw) return '';
      try {
        const url = new URL(raw, location.href);
        return /^https?:$/.test(url.protocol) ? url.href : '';
      } catch {
        return '';
      }
    };
    const drop = (element) => {
      taken.delete(element);
      element.removeAttribute('data-ap-media');
      if (hosted === element) {
        hosted = null;
        punch(null);
        raise();
        tell({ do: 'stop' });
      }
      send(element, 'emptied');
    };
    const claim = (element) => {
      const url = sourceOf(element);
      const known = taken.get(element);
      if (known && known.url === url) return known;
      if (known) drop(element);
      if (element.tagName !== 'VIDEO' || !/\.(mpd|m3u8)($|\?)/i.test(url)) return null;
      const now = { url, position: 0, length: 0, start: 0, state: 0, paused: true, ended: false,
        failed: false, fresh: false, connected: false };
      taken.set(element, now);
      element.setAttribute('data-ap-media', '');
      element.preload = 'none';
      native.pause.call(element);
      // Die Seite wartet auf diese Ereignisse, bevor sie abspielt.
      setTimeout(() => {
        if (taken.get(element) !== now) return;
        for (const name of ['loadstart', 'loadedmetadata', 'loadeddata', 'canplay', 'canplaythrough']) {
          send(element, name);
        }
        if (element.autoplay) element.play();
      });
      return now;
    };

    // Was die Seite selbst abspielt. Solange man es hört, hält der Player den Sender an;
    // füllt es die Seite, holt er sich davon das Bild fürs Ambilight.
    const own = new Set();
    const audible = (element) => !taken.has(element) && !element.paused && !element.ended
      && !element.muted && element.volume > 0 && !(element.duration < 1);
    const fills = (element) => {
      if (taken.has(element) || element.tagName !== 'VIDEO' || element.paused || element.ended) {
        return false;
      }
      const box = element.getBoundingClientRect();
      return box.width * box.height >= 0.5 * innerWidth * innerHeight;
    };
    // Meldet Änderungen; das Ende erst mit Verzug, damit zwischen zwei Spots nichts springt.
    const changes = (what, delay) => {
      let told = false;
      let timer = 0;
      return (on) => {
        if (on) {
          clearTimeout(timer);
          timer = 0;
          if (!told) {
            told = true;
            tell({ do: what, on });
          }
        } else if (told && !timer) {
          timer = setTimeout(() => {
            timer = 0;
            told = false;
            tell({ do: what, on });
          }, delay);
        }
      };
    };
    const quiet = changes('quiet', 3000);
    const picture = changes('picture', 1500);
    const listen = () => {
      const playing = [...own];
      quiet(playing.some(audible));
      picture(playing.some(fills));
    };
    const watch = (element) => {
      if (!own.has(element)) {
        own.add(element);
        for (const name of ['playing', 'pause', 'ended', 'emptied', 'volumechange']) {
          element.addEventListener(name, listen);
        }
      }
      listen();
    };

    if (element5) {
      element5.play = function () {
        const now = claim(this);
        if (!now) {
          watch(this);
          return native.play.call(this);
        }
        if (hosted === this && !now.ended) {
          if (now.paused) {
            now.paused = false;
            tell({ do: 'resume' });
            send(this, 'play');
            send(this, 'playing');
          }
        } else {
          leave();
          if (hosted && hosted !== this) drop(hosted);
          hosted = this;
          Object.assign(now, { paused: false, ended: false, fresh: true, state: 0 });
          punch(this);
          sink(this);
          tell({ do: 'play', url: now.url });
          send(this, 'play');
          send(this, 'waiting');
        }
        return Promise.resolve();
      };
      element5.pause = function () {
        const now = taken.get(this);
        if (!now) return native.pause.call(this);
        if (now.paused) return undefined;
        now.paused = true;
        if (hosted === this) tell({ do: 'pause' });
        send(this, 'pause');
        return undefined;
      };
      element5.load = function () {
        if (!claim(this)) native.load.call(this);
      };
      element5.canPlayType = function (type) {
        return /dash\+xml|mpegurl/i.test(type) ? 'probably' : native.canPlayType.call(this, type);
      };

      // Für übernommene Videos kommen diese Angaben vom Player.
      const wrap = (name, get, set) => {
        const own = Object.getOwnPropertyDescriptor(element5, name);
        if (!own) return;
        Object.defineProperty(element5, name, {
          configurable: true,
          enumerable: own.enumerable,
          get() {
            const now = taken.get(this);
            return now ? get(now) : own.get.call(this);
          },
          set(v) {
            const now = taken.get(this);
            if (!now) own.set?.call(this, v);
            else set?.call(this, now, v);
          },
        });
      };
      const range = (now) => ({ length: now.length > 0 ? 1 : 0, start: () => 0, end: () => now.length / 1000 });
      wrap('currentTime', (now) => (now.start || now.position) / 1000, function (now, seconds) {
        const ms = Math.round(seconds * 1000);
        if (hosted === this && !now.fresh) {
          now.position = ms;
          now.ended = false;
          tell({ do: 'seek', ms });
          send(this, 'seeking');
          send(this, 'seeked');
        } else {
          now.start = ms;
        }
      });
      wrap('duration', (now) => (now.length > 0 ? now.length / 1000 : NaN));
      wrap('paused', (now) => now.paused);
      wrap('ended', (now) => now.ended);
      wrap('seeking', () => false);
      wrap('readyState', () => 4);
      wrap('networkState', () => 1);
      wrap('error', (now) => (now.failed ? { code: 4, message: '' } : null));
      wrap('buffered', range);
      wrap('seekable', range);
      wrap('currentSrc', (now) => now.url);

      for (const name of ['loadstart', 'loadedmetadata', 'loadeddata', 'canplay', 'canplaythrough',
        'durationchange', 'play', 'playing', 'pause', 'waiting', 'stalled', 'suspend', 'abort',
        'emptied', 'error', 'ended', 'timeupdate', 'progress', 'seeking', 'seeked']) {
        addEventListener(name, (event) => {
          if (!event.isTrusted) return;
          let element = event.target;
          if (element?.tagName === 'SOURCE') element = element.parentElement;
          if (!(element instanceof HTMLMediaElement)) return;
          if (taken.has(element)) {
            event.stopImmediatePropagation();
            // Spielt das Element trotzdem an, wird es gleich wieder angehalten.
            if (name === 'play' || name === 'playing') native.pause.call(element);
          } else if (name === 'playing' || name === 'pause' || name === 'ended') {
            watch(element);
          }
        }, true);
      }

      const consider = (node) => {
        const element = node.tagName === 'SOURCE' ? node.parentElement : node;
        if (element?.tagName === 'VIDEO') claim(element);
      };
      new MutationObserver((records) => {
        for (const record of records) {
          if (record.type === 'attributes') consider(record.target);
          else {
            for (const node of record.addedNodes) {
              if (node.nodeType !== 1) continue;
              consider(node);
              node.querySelectorAll('video').forEach(consider);
            }
          }
        }
      }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['src'] });
    }

    // Stand des übernommenen Videos.
    const report = (state, position, length) => {
      const element = hosted;
      const now = taken.get(element);
      if (!now) return;
      // Eine Meldung kann noch vom Video davor stammen.
      if (now.fresh && state !== 3 && state !== 1) return;
      now.fresh = false;
      if (length > 0 && length !== now.length) {
        now.length = length;
        send(element, 'durationchange');
      }
      if (state === 1) {
        if (now.start > 0) {
          tell({ do: 'seek', ms: now.start });
          now.position = now.start;
          now.start = 0;
          return;
        }
        now.position = position;
        if (now.state !== 1) send(element, 'playing');
        send(element, 'timeupdate');
      } else if (state === 5 && !now.ended) {
        now.ended = true;
        now.paused = true;
        now.position = now.length;
        for (const name of ['timeupdate', 'pause', 'ended']) send(element, name);
      } else if (state === 6 && !now.failed) {
        now.failed = true;
        send(element, 'error');
      }
      now.state = state;
    };
    window.__apMedia = (state, position, length) => {
      if (hosted) return report(state, position, length);
      if (!current) return;
      const now = media(current);
      now.position = position;
      now.length = length;
      change(current, state);
      if (state === 1) emit(current, 'PlayPositionChanged', position);
    };
    // Verschwindet das Video mit der Seite oder aus ihr, ist es auch zu Ende.
    setInterval(() => {
      if (current && !current.isConnected) leave();
      const now = hosted && taken.get(hosted);
      if (now) {
        if (hosted.isConnected) {
          now.connected = true;
          if (now.ended || now.failed) raise();
          else sink(hosted);
        } else if (now.connected) drop(hosted);
      }
      listen();
    }, 500);
    addEventListener('pagehide', () => {
      leave();
      if (hosted) drop(hosted);
      tell({ do: 'quiet', on: false });
      tell({ do: 'picture', on: false });
    });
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

    // Stoppt oder bindet eine Seite das TV-Bild, wartet sie mitunter auf die Meldung darüber,
    // etwa vor dem Start eines Videos.
    const tune = (element, state) => {
      if (element.playState === state) return;
      element.playState = state;
      setTimeout(() => {
        if (element.playState === state) emit(element, 'PlayStateChange', state);
      });
    };
    method('getOwnerApplication', () => application);
    method('bindToCurrentChannel', function () { tune(this, 2); return channel; });
    method('createChannelObject', () => channel);
    method('getChannelConfig', () => ({
      currentChannel: channel,
      channelList: Object.assign(list([channel]), { getChannelByTriplet: () => channel }),
    }));
    for (const name of ['setChannel', 'nextChannel', 'prevChannel', 'release', 'setVolume',
      'setFullScreen', 'selectComponent', 'unselectComponent',
      'addStreamEventListener', 'removeStreamEventListener']) method(name, nothing);
    method('stop', function () {
      if (!isMedia(this)) tune(this, 3);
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

  // Manche Dialoge sind abgeschottet (Shadow DOM), der Fokus sitzt dann in ihrem Inneren.
  const focused = () => {
    let at = document.activeElement || document.body || document.documentElement;
    while (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement;
    return at;
  };

  // Ohne echten Fensterfokus malt Chromium dort keinen Rahmen, und man drückte blind,
  // womöglich auf „Zustimmen“. Den Rahmen zeichnen wir deshalb selbst.
  let framed = null;
  setInterval(() => {
    const at = focused();
    const now = at && at.getRootNode() !== document ? at : null;
    if (now === framed) return;
    if (framed) framed.style.outline = '';
    if (now) now.style.outline = '4px solid #ff9900';
    framed = now;
  }, 200);

  const press = (code) => {
    const target = focused();
    for (const type of ['keydown', 'keyup']) {
      target.dispatchEvent(new KeyboardEvent(type, {
        keyCode: code, which: code, bubbles: true, cancelable: true, composed: true,
      }));
    }
  };
  window.__apKey = press;
})();
