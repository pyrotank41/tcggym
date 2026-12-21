const paths = {
  verified: 'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0M7 12l3 3 7-7',
  anchor: 'M12 9v12M8 12h8M3 15a9 6 0 0 0 18 0M3 19v-4h4m10 0h4v4M15 6a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  cards: 'M5 15 3 6l11-3 2 8M9 8h12v13H9Z',
  download: 'M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4',
  code: 'm7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16',
  external: 'M5 19 19 5M6 5h13v13',
  menu: 'M3 6h18M3 12h18M3 18h18',
  close: 'M5 5l14 14M5 19 19 5',
  moon: 'M21 13A9 9 0 0 1 11 3a9.1 9.1 0 1 0 10 10Z',
  sun: 'M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0M12 2v1m0 18v1M2 12h1m18 0h1M5 5l.8.8m12.4 12.4.8.8M5 19l.8-.8M18.2 5.8 19 5',
  chart: 'M3 20h18M6 16v-6m6 6V4m6 12V8',
  refresh: 'M3 11a9 9 0 1 1 2 7M3 5v6h6',
}

export function icon(name) {
  return `<svg class="icon ${name}" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[name]}"/></svg>`
}
