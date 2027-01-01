// A letter to Alfred. The original page and its links also work without this script.
(() => {
  'use strict';

  const root = document.documentElement;
  const site = new URL('.', document.currentScript.src);
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const ease = 'cubic-bezier(.33,0,.2,1)';
  const clamp = x => Math.max(0, Math.min(1, x));
  const store = (key, value, session = false) => {
    try {
      const storage = session ? sessionStorage : localStorage;
      if (value === undefined) return storage.getItem('lt-' + key);
      if (value === null) storage.removeItem('lt-' + key);
      else storage.setItem('lt-' + key, value);
    } catch { return null; }
  };
  const el = (tag, name, text) => {
    const node = document.createElement(tag);
    node.className = name;
    if (text) node.textContent = text;
    return node;
  };
  const q = (selector, parent = document) => parent.querySelector(selector);
  const home = el('span', 'lt-home');
  const live = el('span', 'lt-live');
  const sound = el('button', 'lt-sound');
  let figure, front, greeting, scene, reloadGuard;
  function markScrolled() { root.classList.toggle('lt-scrolled', scrollY > 0); }
  window.addEventListener('scroll', markScrolled, {passive:true});
  markScrolled();

  function portrait() {
    const figure = el('span', 'lt-alfred');
    figure.setAttribute('aria-hidden', 'true');
    figure.innerHTML = `
      <svg viewBox="102 102 820 820" fill="var(--lt-navy)" focusable="false">
        <defs>
          <g id="lt-glove" stroke-linecap="round" stroke-linejoin="round">
            <path fill="var(--lt-sleeve)" d="M136 940Q131 885 186 826L279 873L254 954Z"/>
            <path fill="var(--lt-cuff)" stroke="var(--lt-cuff-edge)" stroke-width="3" d="M167 851L193 813L276 846L271 894Q212 898 167 851Z"/>
            <circle cx="195" cy="856" r="7"/>
            <path fill="var(--lt-glove)" stroke="var(--lt-glove-edge)" stroke-width="3" d="M189 825C165 787 168 741 192 720Q210 703 224 719L229 757
              L262 738C287 724 299 747 281 761L267 770C290 766 297 788 279 799Q290 810 273 823
              Q277 838 254 845Q213 854 189 825Z"/>
            <path fill="none" stroke="var(--lt-glove-edge)" stroke-width="3.5" d="M267 770L239 787M279 799L249 812M273 823L253 831"/>
          </g>
        </defs>
        <rect x="102" y="102" width="820" height="820" rx="155" fill="var(--lt-tile)"/>
        <g class="lt-breathe">
          <path d="M167 906Q195 732 226 713L400 646H624L798 713Q829 732 857 906V936H167Z"/>
          <path fill="var(--lt-shirt)" d="M424 614L443 575H581L600 614L651 681L560 938H464L373 681Z"/>
          <path fill="var(--lt-lapel)" d="M425 614Q410 620 373 657L336 731L378 756L316 739Q310 738 313 747Q350 851 410 938H476
            Q404 690 425 614M599 614Q614 620 651 657L688 731L646 756L708 739Q714 738 711 747Q674 851 614 938H548Q620 690 599 614"/>
          <path fill="var(--lt-skin)" d="M427 550H597L598 614Q566 648 512 680Q458 648 426 614Z"/>
          <path fill="var(--lt-skin-shadow)" d="M427 551H597V596Q512 694 427 596Z"/>
          <path d="M512 699C491 679 445 658 441 669Q428 702 441 736C445 747 491 726 512 706
            C533 726 579 747 583 736Q596 702 583 669C579 658 533 679 512 699Z"/>
          <circle cx="512" cy="702.5" r="21" fill="var(--lt-blue)"/>
          <g class="lt-nod"><g class="lt-head">
            <path fill="var(--lt-skin-shadow)" d="M382 415C320 375 347 509 390 499H634C677 509 704 375 642 415Z"/>
            <path fill="var(--lt-skin)" d="M367 384Q374 430 389 510C397 552 408 566 459 607C487 630 537 630 565 607
              C616 566 627 552 635 510Q650 430 657 384L617 268L438 253L377 314Z"/>
            <path d="M364 409Q332 278 395 252C429 176 582 185 611 244C680 254 675 335 660 409Q657 409 654 411L647 439L638 444
              C641 372 622 376 626 354Q632 308 595 287Q547 312 485 299C432 283 391 290 398 357C401 374 382 373 386 444
              L377 439L370 411Q367 409 364 409Z"/>
            <g class="lt-brows">
              <path d="M411 392Q429 372 471 380C483 382 482 397 471 395Q432 388 416 398C411 401 408 396 411 392
                M613 392Q595 372 553 380C541 382 542 397 553 395Q592 388 608 398C613 401 616 396 613 392"/>
            </g>
            <g class="lt-gaze">
              <g class="lt-eyes">
                <ellipse cx="449" cy="428" rx="12" ry="15.5"/><ellipse cx="575" cy="428" rx="12" ry="15.5"/>
                <g fill="var(--lt-glint)" opacity=".86"><circle cx="445" cy="422" r="2.6"/><circle cx="571" cy="422" r="2.6"/></g>
              </g>
              <path class="lt-lids" fill="var(--lt-skin)" d="M431 400H467V417Q449 406 431 417ZM557 400H593V417Q575 406 557 417Z"/>
            </g>
            <path fill="none" d="M500 426C500 459 483 473 494 485Q511 502 531 485" stroke="var(--lt-nose)" stroke-width="8.5" stroke-linecap="round"/>
            <path class="lt-mouth" fill="var(--lt-lips)" d="M479 552Q512 571 545 552Q512 571 479 552Z" stroke="var(--lt-lips)" stroke-linejoin="round" stroke-width="8"/>
            <path class="lt-whiskers" d="M512 502C476 474 462 523 436 520C421 519 425 496 441 504C432 489 410 506 419 524
              C431 551 491 547 512 521C533 547 593 551 605 524C614 506 592 489 583 504C599 496 603 519 588 520C562 523 548 474 512 502Z"/>
          </g></g>
        </g>
      </svg>`;
    return figure;
  }

  function enliven(figure) {
    const head = q('.lt-head', figure);
    const eyes = q('.lt-gaze', figure);
    let rest, timer, frame;
    function blink() {
      clearTimeout(timer);
      if (reduced.matches || document.hidden) return;
      timer = setTimeout(() => {
        const timing = {duration: 210, easing: ease};
        q('.lt-eyes', figure).animate({transform:['none', 'scaleY(.13)', 'none']}, timing);
        q('.lt-lids', figure).animate({transform:['none', 'translateY(15px)', 'none']}, timing);
        q('.lt-brows', figure).animate({transform:['none', 'translateY(3px)', 'none']}, timing);
        blink();
      }, 3000 + Math.random() * 4000);
    }
    function front() {
      cancelAnimationFrame(frame);
      clearTimeout(rest);
      eyes.style.transform = head.style.transform = '';
    }
    function follow(e) {
      if (reduced.matches || scene) return;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const r = figure.getBoundingClientRect();
        const dx = e.clientX - r.left - r.width / 2;
        const dy = e.clientY - r.top - r.height * .398;
        const distance = Math.hypot(dx, dy);
        if (distance < Math.max(32, r.width * .21)) return front();
        const k = 1 / Math.max(distance, 240);
        eyes.style.transform = `translate(${4 * dx * k}px,${4 * dy * k}px)`;
        head.style.transform = `rotate(${1.85 * dx * k}deg)`;
        clearTimeout(rest);
        rest = setTimeout(front, e.pointerType === 'touch' ? 1150 : 4000);
      });
    }
    window.addEventListener('pointermove', follow, {passive:true});
    window.addEventListener('pointerdown', follow, {passive:true});
    root.addEventListener('pointerleave', e => { if (e.pointerType !== 'touch') front(); });
    document.addEventListener('visibilitychange', blink);
    reduced.addEventListener('change', () => { front(); blink(); });
    blink();
    return front;
  }

  // Each pose is a pair of lip curves. The smile is also the resting pose in every gap.
  const lips = [
    'M479 552Q512 571 545 552Q512 571 479 552Z',
    'M484 548Q512 540 540 548Q512 604 484 548Z',
    'M474 548Q512 555 550 548Q512 583 474 548Z',
    'M495 557Q512 522 529 557Q512 599 495 557Z',
    'M491 554Q512 545 533 554Q512 576 491 554Z',
    'M483 552Q512 549 541 552Q512 577 483 552Z',
    'M480 551Q512 565 544 551Q512 574 480 551Z'
  ];
  let currentPose = 0;
  function pronounce(letter = '') {
    const pose = !letter || /[mbp]/i.test(letter) ? 0 :
      /a/i.test(letter) ? 1 : /[eiy]/i.test(letter) ? 2 : /o/i.test(letter) ? 3 :
      /[uwr]/i.test(letter) ? 4 : /[fvsz]/i.test(letter) ? 6 : 5;
    if (currentPose === pose) return;
    currentPose = pose;
    const mouth = q('.lt-mouth', figure);
    mouth.classList.toggle('lt-speaking', !!pose);
    mouth.setAttribute('d', lips[pose]);
    q('.lt-whiskers', figure).style.transform = pose ? `translateY(-${pose % 3 + 2}px)` : '';
  }

  const speaker = `<svg viewBox="0 0 24 24" aria-hidden="true">
    <path d="M3 9h4l6-5v16l-6-5H3z"/><path class="lt-on" d="M16 8q4 4 0 8M19 5q7 7 0 14"/>
    <path class="lt-off" d="M16 9l6 6m0-6-6 6"/></svg>`;
  let voice = store('voice') !== 'off';
  let speech, cues;
  function setVoice(on) {
    voice = on;
    sound.setAttribute('aria-pressed', String(on));
    sound.title = `${on ? 'Mute' : 'Unmute'} Alfred`;
  }
  function stopSpeech() {
    if (!speech) return;
    speech.cancelled = true;
    clearTimeout(speech.timeout);
    speech.finish?.();
    speech = null;
    pronounce();
  }

  function silentTiming(words) {
    let t = 0;
    return words.map(word => {
      const start = t, end = start + .125 + .022 * word.length;
      t = end + (word.endsWith('.') ? .26 : /[,:]$/.test(word) ? .15 : .045);
      return [word, start, end];
    });
  }
  // The media clock can pause, skip or seek. Always derive both captions and lips from it.
  function sayLine(run, name, spans, timings, onDuration, onRejected) {
    const words = spans.map(span => span.textContent);
    const cuesForLine = timings?.[name];
    const valid = Array.isArray(cuesForLine) && cuesForLine.length === words.length && cuesForLine.every((cue, i) =>
      Array.isArray(cue) && cue[0] === words[i] && Number.isFinite(cue[1]) && Number.isFinite(cue[2]) && cue[2] > cue[1]);
    const table = valid ? cuesForLine : silentTiming(words);
    const letters = words.map(w => w.replace(/[^a-z]/gi, ''));
    return new Promise(resolve => {
      let audio, frame, previous = -1, start = performance.now(), last = start, position = 0;
      function draw(time) {
        const i = table.findIndex(([, , end]) => time < end);
        const count = i < 0 ? table.length : i + (time >= table[i][1] ? 1 : 0);
        if (count !== previous) {
          spans.forEach((span, n) => span.classList.toggle('lt-spoken', n < count));
          previous = count;
        }
        if (reduced.matches || i < 0 || count === i) return pronounce();
        const [, from, to] = table[i];
        pronounce(letters[i][Math.floor(letters[i].length * (time - from) / (to - from))]);
      }
      function finish() {
        cancelAnimationFrame(frame);
        audio?.pause();
        audio = null;
        draw(Infinity);
        run.finish = run.mute = null;
        resolve();
      }
      function fallback() {
        if (!audio) return;
        audio.pause();
        audio = null;
        start = performance.now() - position * 1000;
      }
      function tick(now) {
        if (audio) {
          if (audio.ended) return finish();
          if (audio.currentTime !== position) last = now;
          position = audio.currentTime;
          if (audio.error || now - last > 1800) fallback();
        }
        const time = audio ? position : (now - start) / 1000;
        if (!audio && time >= table[table.length - 1][2] + .22) return finish();
        draw(time);
        frame = requestAnimationFrame(tick);
      }
      run.finish = finish;
      run.mute = fallback;
      function rejected(error) {
        if (run !== speech || run.cancelled || !voice) return;
        run.aloud = false;
        if (error.name === 'NotAllowedError') onRejected?.();
        fallback();
      }
      if (valid && !document.hidden && voice && run.aloud) {
        try {
          audio = new Audio(new URL(`voice/${name}.mp3`, site));
          audio.onloadedmetadata = () => { if (audio) onDuration?.(audio.duration); };
          audio.play().catch(error => { if (audio) rejected(error); });
        } catch (error) { rejected(error); }
      }
      frame = requestAnimationFrame(tick);
    });
  }

  async function speak(box, lines, aloud, address = '', onDuration, onRejected) {
    stopSpeech();
    const run = speech = {aloud};
    box.replaceChildren();
    const groups = lines.map(([, ...paragraphs]) => {
      const spans = [];
      for (const paragraph of paragraphs) {
        const p = el('p', '');
        for (const word of paragraph.split(' ')) {
          const span = el('span', '', word);
          if (p.lastChild) p.append(p.lastChild.textContent === 'welcome.' ? el('br', '') : ' ');
          p.append(span);
          spans.push(span);
        }
        box.append(p);
      }
      return spans;
    });
    live.textContent = [...lines.flatMap(([, ...text]) => text), address].join(' ').trim();
    if (!cues) {
      const response = fetch(new URL('voice/words.json', site))
        .then(r => r.ok ? r.json() : null).catch(() => null);
      cues = await Promise.race([response, new Promise(done => { run.timeout = setTimeout(done, 1200); })]);
      clearTimeout(run.timeout);
    }
    for (const [i, [name]] of lines.entries()) {
      if (run.cancelled) return;
      await sayLine(run, name, groups[i], cues, onDuration, onRejected);
    }
    if (speech === run) speech = null;
  }

  function focusMain() {
    const main = q('main');
    if (!main) return;
    const original = main.getAttribute('tabindex');
    main.classList.add('lt-main-focus');
    main.tabIndex = -1;
    main.addEventListener('blur', () => {
      main.classList.remove('lt-main-focus');
      if (original === null) main.removeAttribute('tabindex');
      else main.setAttribute('tabindex', original);
    }, {once:true});
    main.focus({preventScroll:true});
  }

  const pageParts = () => document.querySelectorAll('body > :is(.skip,header,main,footer,.glayout)');
  function welcome() {
    reloadGuard?.start();
    const hour = new Date().getHours();
    const time = hour < 12 ? 'morning' : hour < 18 ? 'afternoon' : 'evening';
    const lines = [
      [time, `Good ${time}, and welcome. My name is Alfred.`],
      ['care', 'I look after the versions of your files: documents, data and pictures, on your own computer.',
        'Please scroll, and I shall show you in.']
    ];
    const space = el('div', 'lt-space');
    const stage = el('div', 'lt-greeting');
    stage.innerHTML = `<div class="lt-curtain" aria-hidden="true"></div>
      <div class="lt-pair"><div class="lt-seat"></div><div class="lt-words" aria-hidden="true"></div></div>
      <div class="lt-actions"><button class="lt-hear" type="button">${speaker}<span></span></button>
      <button class="lt-skip" type="button">Skip</button></div>
      <div class="lt-activation" role="status"></div>
      <div class="lt-hint" aria-hidden="true" hidden>Scroll
        <svg viewBox="0 0 20 24"><path d="M10 1v20m-7-7 7 7 7-7"/></svg></div>`;
    const seat = q('.lt-seat', stage), words = q('.lt-words', stage);
    const hear = q('.lt-hear', stage), hint = q('.lt-hint', stage);
    const activation = q('.lt-activation', stage);
    const skip = q('.lt-skip', stage), actions = q('.lt-actions', stage);
    const credit = q('footer .lt-credit');
    if (credit) actions.prepend(credit.cloneNode(true));
    const parts = pageParts();
    let activationNeeded = false, visible = false, serial = 0;
    function syncButton() {
      hear.classList.toggle('lt-muted', !voice);
      q('span', hear).textContent = voice ? 'Mute' : 'Unmute';
    }
    function complete() {
      serial++;
      stopSpeech();
      words.querySelectorAll('span').forEach(span => span.classList.add('lt-spoken'));
      hint.hidden = reduced.matches || activationNeeded;
    }
    async function greet(aloud) {
      const turn = ++serial;
      hint.hidden = true;
      try {
        await speak(words, lines, aloud, '', null, () => {
          if (!visible || !aloud || !voice) return;
          activationNeeded = true;
          activation.textContent = 'Click anywhere to hear Alfred';
        });
        if (turn === serial) complete();
      } catch { dismiss(); }
    }
    function show(on) {
      visible = on;
      stage.hidden = !on;
      parts.forEach(node => { node.inert = on; });
      if (on) seat.append(figure);
      else {
        activationNeeded = false;
        activation.textContent = '';
        complete();
        reloadGuard?.release();
        home.append(figure);
        figure.style.transform = '';
        live.textContent = '';
        root.classList.remove('lt-intro');
        root.classList.toggle('lt-scrolled', scrollY > 0);
      }
    }
    function resumeFromGesture(e) {
      if (e.type === 'keydown' && !['Enter',' '].includes(e.key)) return;
      if (!activationNeeded || !visible || !voice || e.target.closest?.('button,a,input,select,textarea,[role=button]')) return;
      activationNeeded = false;
      activation.textContent = '';
      greet(true);
    }
    stage.addEventListener('click', resumeFromGesture, true);
    document.addEventListener('keydown', resumeFromGesture, true);
    // A real stretch of document drives both directions. No wheel or touch events are captured.
    function scroll() {
      const height = space.offsetHeight;
      const p = clamp(scrollY / height);
      if (reduced.matches && p > 0) return dismiss();
      if (p >= 1 && !visible) return;
      if (visible !== (p < 1)) show(p < 1);
      const offset = (height - scrollY) * .91;
      for (const node of parts) node.style.transform = visible ? `translateY(${-offset}px)` : '';
      if (!visible) return;
      const from = seat.getBoundingClientRect(), to = home.getBoundingClientRect();
      const x = (to.left - from.left) * p;
      const y = (to.top - from.top) * p - Math.sin(p * Math.PI) * height * .09;
      const scale = 1 - (1 - to.width / from.width) * p;
      figure.style.transform = `translate(${x}px,${y}px) scale(${scale})`;
      const fade = clamp(1 - p * 2.25);
      words.style.opacity = actions.style.opacity = hint.style.opacity = activation.style.opacity = fade;
      words.style.transform = `translateY(${-p * 64}px)`;
      actions.inert = fade < .15;
      q('.lt-curtain', stage).style.opacity = 1 - p * p * (3 - 2 * p);
    }
    function dismiss(focus = false) {
      const y = Math.max(0, scrollY - space.offsetHeight);
      window.removeEventListener('scroll', scroll);
      window.removeEventListener('resize', scroll);
      document.removeEventListener('keydown', resumeFromGesture, true);
      show(false);
      for (const node of parts) node.style.transform = '';
      stage.remove();
      space.remove();
      greeting = null;
      window.scrollTo({top:y, behavior:'instant'});
      if (focus) focusMain();
    }
    function toggleVoice() {
      setVoice(!voice);
      store('voice', voice ? 'on' : 'off');
      syncButton();
      if (!voice) {
        activationNeeded = false;
        activation.textContent = '';
        speech?.mute?.();
        hint.hidden = reduced.matches;
      } else if (visible) greet(true);
    }
    greeting = {dismiss, complete, get visible() { return visible; }};
    skip.onclick = () => dismiss(true);
    hear.onclick = toggleVoice;
    syncButton();
    document.body.prepend(space, stage);
    show(true);
    greet(voice);
    scroll();
    window.addEventListener('scroll', scroll, {passive:true});
    window.addEventListener('resize', scroll);
    document.fonts?.ready.then(() => { if (greeting) scroll(); });
    store('greeted', 'yes');
  }

  // Keep the real page in place. Retain only the branches visible through this third of
  // the viewport, using their painted positions (including sticky rails and scroll offsets).
  function imprint(top, bottom) {
    const face = el('div', 'lt-face');
    function copy(node, parent, bounds) {
      if (node.nodeType === Node.TEXT_NODE) {
        parent.append(node.cloneNode());
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE || node.matches('script,style,video,iframe,object,defs,[hidden]')) return;
      const svgPart = node.ownerSVGElement;
      const r = svgPart ? bounds : node.getBoundingClientRect();
      if (!svgPart && (r.bottom <= top || r.top >= bottom || r.right <= 0 || r.left >= innerWidth || !r.height)) return;
      const style = svgPart ? null : getComputedStyle(node);
      if (style?.visibility === 'hidden') return;
      const item = node.cloneNode(false);
      item.removeAttribute('id');
      parent.append(item);
      // Keep inline formatting and table columns together. Position block children independently
      // so omitting a thousand preceding paragraphs cannot shift the lines in this window.
      if (style && !/^(inline|table-)/.test(style.display) && !node.matches('svg,br,wbr') &&
          !node.closest('.brand, .lt-sound, .hash, .btn, .gtop-links, .nav-tools, .gbar-tools, .nav-links')) {
        Object.assign(item.style, {
          position:'absolute', left:`${r.left - bounds.left}px`, top:`${r.top - bounds.top}px`,
          margin:'0', width:`${r.width}px`, height:`${r.height}px`, transform:'none', insetInlineEnd:'auto'
        });
      }
      const origin = item.style.position === 'absolute' ?
        {left:r.left + node.clientLeft, top:r.top + node.clientTop} : bounds;
      if (node.matches('pre > code') && !node.childElementCount && r.height > innerHeight) {
        const leading = parseFloat(style.lineHeight);
        const start = Math.max(0, Math.floor((top - r.top) / leading));
        item.style.paddingTop = `${start * leading}px`;
        item.style.display = 'block';
        item.textContent = node.textContent.split('\n').slice(start, Math.ceil((bottom - r.top) / leading)).join('\n');
      } else {
        for (const child of node.childNodes) copy(child, item, origin);
      }
    }
    for (const node of pageParts()) copy(node, face, {left:0, top});
    return face;
  }

  function sheet(run) {
    const paper = el('div', 'lt-sheet');
    paper.inert = true;
    paper.setAttribute('aria-hidden', 'true');
    const third = innerHeight / 3;
    for (const [index, name] of ['middle', 'bottom', 'top'].entries()) {
      const row = [1, 2, 0][index];
      const panel = el('div', `lt-panel lt-${name}`);
      panel.append(imprint(row * third, (row + 1) * third));
      if (row !== 1) panel.append(el('div', 'lt-reverse'));
      paper.append(panel);
    }
    run.layer.append(paper);
    return paper;
  }

  function move(node, frames, duration, delay = 0, easing = ease) {
    const animation = node.animate(frames, {
      duration, delay, fill:'forwards', easing
    });
    // The live SVG survives the scene. A filled animation would override pointer
    // tracking even after a full nod, or freeze him mid-glance on Escape.
    if (figure.contains(node)) scene.poses.push(animation);
  }
  function step(run, name, duration) {
    run.layer.dataset.stage = name;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(resolve, duration);
      run.cancel = () => { clearTimeout(timer); reject(); };
    });
  }
  const fadeOut = (node, duration, delay) => move(node, {opacity:[1,0]}, duration, delay);
  const slide = (node, path, duration, delay) => move(node, {transform:path}, duration, delay);
  const place = (x, y, size = 1, tilt = 0) => `translate(${x}px,${y}px) scale(${size}) rotate(${tilt}deg)`;

  function fold(paper, opening) {
    for (const side of ['top','bottom']) {
      const panel = q('.lt-' + side, paper);
      const turn = `rotateX(${side === 'top' ? -180 : 180}deg)`;
      const delay = (side === 'top') === opening ? 0 : 200;
      if (opening) panel.style.transform = turn;
      slide(panel, opening ? [turn,'rotateX(0deg)'] : ['rotateX(0deg)',turn], opening ? 375 : 540, delay + (opening ? 0 : 135));
    }
  }

  function envelope() {
    const pack = el('div', 'lt-envelope');
    pack.innerHTML = `
      <div class="lt-case">
        <div class="lt-flap"><div class="lt-seal"><span>B</span></div></div>
        <div class="lt-note"></div>
        <div class="lt-pocket"></div>
      </div>
      <div class="lt-address">
        <svg viewBox="0 0 600 300" fill="var(--lt-ink)">
          <g fill="none" stroke="var(--lt-stamp)" stroke-width="1.2">
            <rect x="488" y="25" width="82" height="91" stroke-dasharray="3 3" stroke-width="3"/>
            <rect x="494" y="31" width="70" height="79"/>
            <path d="M503 70q26-52 52 0-26 52-52 0Z"/>
            <path d="M428 71q20-11 40 0t40 0M428 80q20-11 40 0t40 0M428 89q20-11 40 0t40 0" opacity=".52"/>
          </g>
          <text x="520" y="80" font-size="29" font-family="Georgia,serif">B</text>
          <path d="M154 247H512" stroke="var(--lt-rule)"/>
          <defs><mask id="lt-ink" maskUnits="userSpaceOnUse" x="-10" y="-10" width="620" height="320"></mask></defs>
          <g class="lt-script" mask="url(#lt-ink)">
            <text x="33" y="60">From: a visitor,</text>
            <text x="55" y="110"></text>
            <text x="190" y="230" font-size="51">To: Alfred</text>
          </g>
          <g class="lt-pen" opacity="0">
            <g transform="rotate(38)" stroke-linejoin="round">
              <path d="M0 0L-9-19L-6-34H6L9-19Z" fill="var(--lt-nib)" stroke="var(--lt-ink)" stroke-width="1.3"/>
              <path d="M0 0V-19" stroke="var(--lt-ink)"/><circle cy="-19" r="2.6"/>
              <path d="M-7-31L-11-92L-9-179Q-9-198 0-210Q9-198 9-179L11-92L7-31Z"/>
              <path d="M-8-35H8M-9-53H9M-10-164H10M-10-170H10" stroke="var(--lt-pen-band)" stroke-width="3"/>
              <path d="M-6-63L-7-159" stroke="var(--lt-pen-glint)" stroke-width="3"/>
            </g>
          </g>
        </svg>
      </div>`;
    const title = document.title.split(' · ')[0].split(': ')[0];
    q('.lt-script text:nth-child(2)', pack).textContent = title.length > 23 ? title.slice(0, 22).trim() + '…' : title;
    return pack;
  }

  // Measure the installed cursive face. A single travelling mask and the nib follow
  // the same downstrokes, with a pen lift between lines.
  function writeAddress(run, pack, duration) {
    const pen = q('.lt-pen', pack);
    const mask = q('mask', pack);
    const lines = Array.from(pack.querySelectorAll('.lt-script text'), (text, index) => {
      const limit = index === 2 ? 324 : 384;
      const size = parseFloat(getComputedStyle(text).fontSize) * Math.min(1, limit / text.getComputedTextLength());
      text.style.fontSize = size + 'px';
      const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
      let d = '';
      for (let i = 0; i < text.getNumberOfChars(); i++) {
        const {x, y} = text.getStartPositionOfChar(i);
        const w = text.getEndPositionOfChar(i).x - x;
        const high = /[A-Zltfhdb]/.test(text.textContent[i]) ? .69 : .44;
        if (!i) d = `M${x} ${y}`;
        d += `Q${x} ${y-size*high} ${x+w*.62} ${y-size*high}L${x+w*.4} ${y}L${x+w} ${y-size*.12}`;
      }
      path.setAttribute('d', d);
      path.setAttribute('stroke-width', size * .68);
      path.setAttribute('stroke-linecap', 'round');
      path.setAttribute('stroke-linejoin', 'round');
      path.setAttribute('stroke', 'var(--lt-ink)');
      path.setAttribute('fill', 'none');
      mask.append(path);
      const length = path.getTotalLength();
      path.style.strokeDasharray = length;
      path.style.strokeDashoffset = length;
      return {path, length};
    });
    const start = performance.now();
    function trace(now) {
      const t = clamp((now - start) / (duration));
      for (const [i, {path, length}] of lines.entries()) {
        const progress = clamp((t - [0,.31,.64][i]) / [.27,.29,.32][i]);
        if (!progress) continue;
        path.style.strokeDashoffset = (1 - progress) * length;
        const pt = path.getPointAtLength(progress * length);
        pen.setAttribute('transform', `translate(${pt.x} ${pt.y})`);
        pen.setAttribute('opacity', Math.min(1, progress * 12, (1 - progress) * 13));
      }
      if (t < 1) run.trace = requestAnimationFrame(trace);
      else q('.lt-script', pack).removeAttribute('mask');
    }
    run.trace = requestAnimationFrame(trace);
  }

  function bringAlfred(run) {
    const actor = el('div', 'lt-actor');
    actor.setAttribute('aria-hidden','true');
    const hands = el('div', 'lt-hands');
    hands.setAttribute('aria-hidden','true');
    hands.innerHTML = `<svg viewBox="102 102 820 820" fill="var(--lt-navy)">
      <use href="#lt-glove"/><use href="#lt-glove" transform="translate(1024 0) scale(-1 1)"/></svg>`;
    run.layer.append(actor, hands);
    actor.append(figure);
    const r = home.getBoundingClientRect(), a = actor.offsetWidth;
    const origin = place(r.left + r.width / 2 - run.w / 2, Math.max(18, r.top + r.height / 2) - run.h / 2, r.width / a);
    const y = -.05 * run.h;
    const centre = place(0, y);
    slide(actor, [origin, centre], 550);
    slide(hands, [place(0, y + a * .045,.92), centre], 210, 385);
    move(hands, {opacity:[0,1]}, 170, 395);
    return {actor, hands, a, origin, centre, y};
  }

  async function post(run) {
    const paper = sheet(run);
    const pack = envelope();
    pack.setAttribute('aria-hidden','true');
    run.layer.append(pack);
    const flap = q('.lt-flap', pack), seal = q('.lt-seal', pack), note = q('.lt-note', pack);
    const back = q('.lt-case', pack), address = q('.lt-address', pack);
    const w = pack.offsetWidth;
    const folded = `scale(${.88*w/run.w},${1.08*w/run.h})`;
    const small = place(0, 0, Math.min(.7, 1.12 * run.h / run.w), -3);
    const lowered = place(0, w * .205);
    const open = 'rotateX(-170deg)', closed = 'rotateX(0deg)';
    slide(paper, ['none',small], 630);
    fold(paper, false);
    await step(run, 'fold', 865);

    slide(paper, [small,`translateY(${-w*.325}px) ${folded}`], 350);
    slide(pack, [place(0, w * .59), lowered], 350);
    move(pack, {opacity:[0,1]}, 240);
    slide(flap, [closed,open], 335);
    await step(run, 'open', 350);

    paper.remove();
    note.style.visibility = 'visible';
    slide(note, [place(0, -w * .53), 'none'], 365);
    slide(pack, [lowered,'none'], 375);
    await step(run, 'insert', 375);

    flap.style.zIndex = 3;
    slide(flap, [open,closed], 285);
    move(seal, {opacity:[0,1],transform:['scale(.62)','scale(1)']}, 160, 155);
    await step(run, 'seal', 325);

    slide(address, ['rotateY(-180deg)','rotateY(0deg)'], 225);
    slide(back, ['rotateY(0deg)','rotateY(180deg)'], 225);
    await step(run, 'turn', 225);
    writeAddress(run, pack, 1060);
    await step(run, 'write', 1190);

    const {actor, hands, a, origin, centre, y} = bringAlfred(run);
    const scale = .69 * a / w, hold = place(0, y + a * .34, scale);
    slide(pack, [place(0,0), place(Math.min(.13*run.w, w*.32), -a*.22, (1+scale)*.45, 9), hold], 610);
    slide(address, ['rotateY(0deg)','rotateY(-180deg)'], 345, 200);
    slide(back, ['rotateY(180deg)','rotateY(0deg)'], 345, 200);
    await step(run, 'flight', 620);

    slide(flap, [closed,'rotateX(-121deg)'], 270);
    fadeOut(seal, 180);
    const glance = q('.lt-gaze', figure), head = q('.lt-nod', figure);
    const lids = q('.lt-lids', figure), brows = q('.lt-brows', figure);
    slide(glance, ['none','translate(-7px,9px)'], 220);
    slide(lids, ['none','translateY(11px)'], 220);
    slide(brows, ['none','translateY(11px)'], 220);
    const loweredHead = 'translateY(12px) scaleY(.963) rotate(-1deg)';
    slide(head, ['none',loweredHead], 240);
    await step(run, 'receive', 275);

    // Keep the note in his hands while the empty envelope drops away.
    run.layer.append(note);
    note.getAnimations().forEach(animation => animation.cancel());
    note.classList.add('lt-reading');
    const reading = place(0, y + a * .302, scale);
    slide(note, [hold, reading], 260);
    slide(pack, [hold, place(0, y + a * .67, scale, -6)], 365);
    fadeOut(pack, 305);
    slide(glance, ['translate(-7px,9px)','translate(7px,9px)'], 220);
    slide(glance, ['translate(7px,9px)','translate(-7px,12px)'], 105, 220);
    slide(glance, ['translate(-7px,12px)','translate(7px,12px)'], 225, 325);
    slide(glance, ['translate(7px,12px)','none'], 165, 550);
    for (const part of [lids, brows]) slide(part, ['translateY(11px)','none'], 170, 550);
    slide(head, [loweredHead,'none'], 180, 530);
    await step(run, 'read', 735);

    const bow = 'translateY(46px) scaleY(.91) rotate(1.5deg)';
    slide(head, ['none',bow], 280);
    slide(head, [bow,'none'], 310, 280);
    slide(brows, ['none','translateY(-6px)','none'], 570);
    slide(lids, ['none','translateY(15px)','none'], 485);
    await step(run, 'nod', 600);

    if (run.kind === 'outside' || run.kind === 'file') {
      await farewell(run, actor, hands, note, centre);
      if (scene !== run) return;
      if (run.kind === 'outside') {
        run.delivered = true;
        location.assign(run.url);
        run.exitTimer = setTimeout(() => clearScene(run), 900);
        return;
      }
      run.delivered = true;
      location.assign(run.url);
    }
    fadeOut(hands, 160);
    run.noteTimer = setTimeout(() => note.classList.remove('lt-reading'), 135);
    slide(actor, [getComputedStyle(actor).transform,origin], 355);
    fadeOut(actor, 155, 185);
    slide(note, [reading, place(0, y + a * .19, scale * 1.22) + ' rotateX(86deg)', 'none'], 355);
    if (run.kind === 'file') move(note, {opacity:[0,1]}, 240);
    await step(run, 'handover', 360);
    if (run.kind === 'page') {
      deliver(run, true);
    } else {
      if (run.kind === 'hash') scrollBehind(run);
      await unfold(run);
    }
  }

  async function farewell(run, actor, hands, note, centre) {
    const file = run.kind === 'file';
    const line = file ? 'Certainly. Your file is on its way. Thank you.' :
      'Certainly. This letter leads outside our house, to the address you see here. Thank you for your visit.';
    const destination = file ? `${run.url.pathname.split('/').pop()} · ${run.url.host}` : run.url.href;
    const pair = el('div', 'lt-pair lt-farewell');
    pair.setAttribute('aria-hidden','true');
    const seat = el('div', 'lt-seat'), message = el('div', 'lt-message'), words = el('div', 'lt-words');
    words.append(el('p','lt-reserve',line));
    message.append(words, el('div', 'lt-url', destination));
    pair.append(seat, message);
    run.layer.append(pair);
    const r = seat.getBoundingClientRect();
    slide(actor, [centre,place(r.left + r.width/2 - run.w/2, r.top + r.height/2 - run.h/2, r.width/actor.offsetWidth)], 360);
    move(pair, {opacity:[0,1]}, 315);
    fadeOut(note, 190);
    fadeOut(hands, 150);
    await step(run, 'announce', 360);
    run.layer.dataset.stage = 'speech';
    const wait = new Promise(resolve => { run.waitTimer = setTimeout(resolve, 1950); });
    await speak(words, [[run.kind, line]], voice, destination, seconds => {
      if (isFinite(seconds)) arm(run, Math.max(14000, performance.now() - run.start + seconds * 1000 + 2000));
    });
    await wait;
    if (scene === run && file) fadeOut(pair, 225);
  }

  function returnHome(run) {
    for (const pose of run.poses) pose.cancel();
    run.poses.length = 0;
    home.append(figure);
  }
  async function unfold(run) {
    returnHome(run);
    for (const child of [...run.layer.children]) if (child !== run.hint) child.remove();
    clearTimeout(run.skipTimer);
    run.hint.hidden = false;
    run.hint.focus({preventScroll:true});
    const paper = sheet(run);
    const w = Math.min(.84 * run.w,.69 * run.h,560);
    const small = place(0, 0, Math.min(.7, 1.12 * run.h / run.w), -2);
    slide(paper, [`scale(${.88*w/run.w},${1.08*w/run.h})`,small], 270);
    slide(paper, [small,'none'], 450, 270);
    fold(paper, true);
    await step(run, 'unfold', 735);
    const picture = run.kind === 'picture' && run.link;
    clearScene(run);
    if (picture) openPicture(picture);
    else focusMain();
  }

  // A single owner for the overlay, the watchdog and any in-flight navigation.
  function arm(run, limit) {
    clearTimeout(run.guard);
    run.guard = setTimeout(() => skipScene(run), limit - (performance.now() - run.start));
  }
  function begin(url, kind, link) {
    const layer = el('div', 'lt-scene');
    layer.tabIndex = -1;
    const hint = el('button', 'lt-skip', 'Skip');
    hint.type = 'button';
    hint.hidden = true;
    hint.setAttribute('aria-label','Skip letter animation');
    layer.append(hint);
    const run = scene = {
      layer, hint, url, kind, link, start:performance.now(), delivered:kind === 'arrival',
      w:root.clientWidth, h:innerHeight, poses:[]
    };
    hint.onclick = () => skipScene(run);
    run.skipTimer = setTimeout(() => {
      if (scene !== run) return;
      hint.hidden = false;
      hint.focus({preventScroll:true});
    },600);
    arm(run, 13750);
    document.body.append(layer);
    root.classList.toggle('lt-gutter', innerWidth > run.w);
    root.classList.add('lt-busy');
    for (const part of pageParts()) part.inert = true;
    front();
    return run;
  }
  function clearScene(run) {
    if (scene !== run) return;
    scene = null;
    clearTimeout(run.guard);
    clearTimeout(run.skipTimer);
    clearTimeout(run.waitTimer);
    clearTimeout(run.exitTimer);
    clearTimeout(run.noteTimer);
    clearTimeout(run.fontTimer);
    cancelAnimationFrame(run.trace);
    run.cancel?.();
    stopSpeech();
    returnHome(run);
    run.layer.remove();
    root.classList.remove('lt-busy','lt-arriving','lt-gutter');
    for (const part of pageParts()) part.inert = false;
    live.textContent = '';
  }
  let replay;
  function openPicture(link) {
    // Hand this one click back to guide.js's enlarged-picture dialog.
    replay = link;
    try { link.click(); } finally { replay = null; }
  }
  function scrollBehind(run) {
    run.delivered = true;
    const hash = run.url.hash;
    if (run.url.href !== location.href) history.pushState(null, '', run.url);
    if (hash) {
      const target = document.getElementById(decodeURIComponent(hash.slice(1)));
      target?.scrollIntoView({behavior:'instant'});
    } else window.scrollTo({top:0,behavior:'instant'});
  }
  function deliver(run, unfold) {
    store('arrival', JSON.stringify({href:run.url.href, at:Date.now(), unfold}), true);
    run.delivered = true;
    location.assign(run.url);
  }
  function skipScene(run) {
    if (!run || run !== scene) return;
    clearScene(run);
    if (run.kind === 'arrival') return focusMain();
    if (run.kind === 'picture') return openPicture(run.link);
    if (run.kind === 'page') return deliver(run, false);
    if (run.delivered) return focusMain();
    if (run.kind === 'hash') {
      try { scrollBehind(run); focusMain(); return; } catch { /* native navigation below */ }
    }
    location.assign(run.url);
  }
  function prefetch(run) {
    const hash = run.link.matches('.chooser li a') && location.hash;
    fetch(run.url, {mode:'same-origin'}).then(async response => {
      if (!hash || !response.ok) return;
      const page = await response.text();
      if (page.includes(`id="${decodeURIComponent(hash.slice(1))}"`)) run.url.hash = hash;
    }).catch(() => {}); // A real navigation still follows if the warm-up failed.
  }

  function click(e) {
    if (e.defaultPrevented || e.button || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey || reduced.matches) return;
    if (scene) {
      if (e.target.closest?.('a[href]')) {
        e.preventDefault();
        e.stopImmediatePropagation();
      }
      return;
    }
    const link = e.target.closest?.('a[href]');
    if (!link || replay === link || link.hasAttribute('download') || (link.target && link.target.toLowerCase() !== '_self')) return;
    const url = new URL(link.href);
    if (!/^https?:$/.test(url.protocol)) return;
    const local = url.origin === site.origin && url.pathname.startsWith(site.pathname);
    const kind = /\/releases\/download\/.*\.(exe|msi|txt)$/i.test(url.pathname) ? 'file' :
      !local ? 'outside' : link.matches('.shot-link') && window.HTMLDialogElement ? 'picture' :
      url.pathname === location.pathname && url.search === location.search ? 'hash' : 'page';
    try {
      greeting?.dismiss();
      const run = begin(url, kind, link);
      e.preventDefault();
      if (kind === 'page') prefetch(run);
      post(run).catch(() => skipScene(run));
    } catch {
      if (scene) {
        e.preventDefault();
        skipScene(scene);
      }
    }
  }

  function navigate() {
    // Let click handlers for the rolling file band, menus, search and tabs run normally.
    // Two guide handlers navigate directly; catch those links before they reach the target.
    window.addEventListener('click', e => {
      if (scene || e.target.closest?.('.shot-link,.chooser li a')) {
        click(e);
        if (e.defaultPrevented) e.stopImmediatePropagation();
      }
    }, true);
    document.addEventListener('click', click);
    window.addEventListener('keydown', e => {
      if (scene && e.key === 'Escape') {
        e.preventDefault();
        e.stopImmediatePropagation();
        skipScene(scene);
        return;
      }
      if (scene) return;
      if (e.key === 'Enter' && e.target.id === 'gs-q' && !reduced.matches) {
        const result = q('#gs-list [aria-selected=true] a');
        if (!result || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        result.click();
      }
    }, true);
    window.addEventListener('popstate', () => { if (scene) clearScene(scene); });
    window.addEventListener('pageshow', e => {
      if (!e.persisted) return;
      if (scene) clearScene(scene);
      greeting?.dismiss();
    });
    reduced.addEventListener('change', () => {
      if (reduced.matches) skipScene(scene);
    });
  }

  async function arrive() {
    if (!ticket.unfold || reduced.matches) return focusMain();
    const run = begin(new URL(location.href), 'arrival');
    try {
      // Wait under the matching folded sheet for fonts, native fragment positioning and guide tabs.
      await Promise.race([document.fonts?.ready, new Promise(resolve => { run.fontTimer = setTimeout(resolve, 350); })]);
      await new Promise(requestAnimationFrame);
      if (run !== scene) return;
      if (location.hash) scrollBehind(run);
      root.classList.remove('lt-arriving');
      await unfold(run);
    } catch { skipScene(run); }
  }

  function init() {
    const icon = q('header .brand img');
    if (!icon || !icon.animate || !getComputedStyle(root).getPropertyValue('--lt-ease')) return;
    figure = portrait();
    home.append(figure);
    (icon.closest('picture') || icon).replaceWith(home);
    front = enliven(figure);
    live.setAttribute('aria-live', 'polite');
    live.setAttribute('aria-atomic', 'true');
    document.body.append(live);
    sound.type = 'button';
    sound.innerHTML = speaker;
    sound.setAttribute('aria-label', 'Alfred’s voice');
    setVoice(voice);
    sound.onclick = () => {
      setVoice(!voice);
      store('voice', voice ? 'on' : 'off');
      if (!voice) speech?.mute?.();
    };
    home.parentElement.after(sound);
    window.addEventListener('keydown', e => {
      if (greeting?.visible && e.key === 'Escape') {
        e.preventDefault();
        greeting.dismiss(true);
      }
    }, true);
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden) return;
      if (greeting?.visible) greeting.complete();
      else stopSpeech();
    });
    window.addEventListener('pagehide', () => {
      if (scene) clearScene(scene);
      greeting?.dismiss();
      stopSpeech();
    });
    navigate();
    if (ticket) arrive().catch(() => skipScene(scene));
    else if (firstVisit) welcome();
  }

  // Read the one-use ticket in the head, before the browser can paint the destination.
  let ticket;
  try {
    const pending = JSON.parse(store('arrival', undefined, true));
    if (pending && pending.href === location.href && Date.now() - pending.at < 15000 &&
        performance.getEntriesByType('navigation')[0]?.type === 'navigate') ticket = pending;
    store('arrival', null, true);
  } catch { /* a malformed ticket is just an ordinary visit */ }
  const firstVisit = location.pathname.replace(/index\.html$/, '') === site.pathname && !location.hash &&
    (new URLSearchParams(location.search).get('greet') === '1' || store('greeted') !== 'yes') &&
    performance.getEntriesByType('navigation')[0]?.type !== 'back_forward';
  if (ticket?.unfold && !reduced.matches) root.classList.add('lt-arriving');
  else if (!ticket && firstVisit) root.classList.add('lt-start','lt-intro');
  // Suppress Chrome's saved reload offset only until this page's greeting is dismissed.
  // Any visitor input before the greeting starts cancels the corrective scroll; pagehide
  // always restores the browser policy so later Back/Forward navigation stays native.
  if (firstVisit && !ticket && performance.getEntriesByType('navigation')[0]?.type === 'reload') {
    const restoration = history.scrollRestoration;
    let active = true, touched = false;
    history.scrollRestoration = 'manual';
    const events = ['wheel','touchstart','pointerdown','keydown'];
    const markTouched = () => { touched = true; };
    const release = () => {
      if (!active) return;
      active = false;
      history.scrollRestoration = restoration;
      for (const event of events) window.removeEventListener(event, markTouched, true);
      window.removeEventListener('pagehide', release);
      reloadGuard = null;
    };
    for (const event of events) window.addEventListener(event, markTouched, {capture:true,passive:true});
    window.addEventListener('pagehide', release, {once:true});
    reloadGuard = {
      start() {
        if (!active) return;
        if (touched) return release();
        window.scrollTo({top:0,behavior:'instant'});
      },
      release
    };
  }
  document.addEventListener('DOMContentLoaded', () => {
    try { init(); }
    catch { greeting?.dismiss(); skipScene(scene); }
    finally {
      root.classList.remove('lt-start');
      if (!greeting) {
        reloadGuard?.release();
        root.classList.remove('lt-intro');
      }
      if (!scene) root.classList.remove('lt-arriving');
    }
  }, {once:true});
})();
