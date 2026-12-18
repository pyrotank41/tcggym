// A repeatable skyline, generated once at build time.
export function landscape() {
  let seed = 79
  function random() {
    seed = seed * 16807 % 2147483647
    return seed / 2147483647
  }
  const range = (max) => Math.floor(random() * max)
  const repeat = (length, draw) => Array.from({ length }, (_, i) => draw(i)).join('')

  function ridge(points, fill, roughness, floor = 600) {
    function segment([x,y], [u,v]) {
      if (u - x < 10) return ` ${u} ${v}`
      const middle = [x + Math.round((u-x)*.5), Math.round((y+v)*.5 + (random()-.5)*Math.sqrt(u-x)*roughness)]
      return segment([x,y], middle) + segment(middle,[u,v])
    }
    const line = points.slice(1).map((point,i) => segment(points[i],point)).join('')
    return `<path fill="${fill}" d="M${points[0].join(' ')}${line} V${floor}H${points[0][0]}Z"/>`
  }
  const stars = repeat(420, () => {
    const x = range(1600), y = range(380)
    return `<circle cx="${x}" cy="${y}" r="${random() < .09 ? 1.45 : .8}" opacity=".${2+range(8)}"/>`
  })
  const clouds = repeat(44, () => {
    const x = 490+range(1200), y = 242+range(174), w = 26+range(160)
    return `<path d="M${x} ${y}l${w} -6 -${range(w)} 4 29 1Z" opacity=".1${range(10)}"/>`
  })
  const reflection = repeat(190, () => {
    const y = range(130), x = 1150 + Math.round((random()-.5)*(y*4+200))
    return `<path d="M${x} ${461+y}h${10+range(90)}" opacity=".${1+range(5)}"/>`
  })
  const woods = repeat(205, i => {
    const x = i*8
    const distance = Math.abs(1180-x)
    const y = 612-Math.round(distance*.24)
    const h = 12+range(distance*.21)
    return `<use href="#pine" transform="translate(${x} ${y}) scale(${(h/100).toFixed(2)})"/>`
  })
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 600" preserveAspectRatio="none">
  <defs>
    <radialGradient id="sky" cx=".735" cy=".76" r=".8" gradientTransform="translate(0 -0.32) scale(1 1.42)">
      <stop stop-color="#ffccab"/><stop offset=".13" stop-color="#ff94bc"/><stop offset=".28" stop-color="#b471db"/>
      <stop offset=".48" stop-color="#6143ae"/><stop offset=".72" stop-color="#342669"/><stop offset="1" stop-color="#1a1533"/>
    </radialGradient>
    <linearGradient id="water" x2="0" y2="1"><stop stop-color="#eb98cb"/><stop offset=".3" stop-color="#8a62c3"/><stop offset="1" stop-color="#372768"/></linearGradient>
    <linearGradient id="shade"><stop stop-color="#171329" stop-opacity=".91"/><stop offset=".37" stop-color="#1a1431" stop-opacity=".82"/><stop offset=".56" stop-color="#211644" stop-opacity=".1"/><stop offset=".75" stop-color="#211644" stop-opacity="0"/><stop offset="1" stop-color="#231942" stop-opacity=".22"/></linearGradient>
    <path id="pine" d="M0-100l8 33-4-2 10 21-6-2 10 22-7-3L23-9 5-12 4 4h-8l-1-16-16 4 10-23-8 3 12-23-8 3 10-22-4 3Z"/>
  </defs>
  <path fill="url(#sky)" d="M0 0h1600v600H0z"/>
  <g fill="#fff4fe">${stars}</g>
  <g fill="#ffd3cc">${clouds}</g>
  ${ridge([[0,332],[615,310],[778,390],[860,330],[938,376],[1062,395],[1184,445],[1390,339],[1422,361],[1553,295],[1600,310]],'#a25aae',2.1)}
  ${ridge([[0,350],[566,304],[681,357],[765,335],[921,422],[1055,398],[1165,454],[1330,400],[1427,358],[1453,380],[1600,316]],'#784698',2.7)}
  ${ridge([[0,373],[510,312],[756,375],[877,426],[973,432],[1098,463],[1274,453],[1398,420],[1519,369],[1600,351]],'#50347f',1.7)}
  <path fill="url(#water)" d="M0 460h1600v140H0z"/>
  <g stroke="#ffd0de" stroke-width="2">${reflection}</g>
  <path d="M0 460h1600" stroke="#ffbfcd" stroke-width="2"/>
  ${ridge([[0,410],[560,315],[700,394],[1000,465],[1080,481]],'#352460',1.45,481)}
  ${ridge([[1280,483],[1425,434],[1520,410],[1600,384]],'#352460',1.45,483)}
  <g fill="#1d163b">${woods}</g>
  ${ridge([[0,285],[471,403],[648,432],[835,511],[995,545],[1090,588],[1190,599],[1270,586],[1396,528],[1600,478]],'#1d163b',1.2)}
  ${ridge([[0,443],[467,464],[755,532],[1078,599],[1340,599],[1480,552],[1600,509]],'#15112a',1.7)}
  <path fill="url(#shade)" d="M0 0h1600v600H0z"/>
  </svg>`
}
