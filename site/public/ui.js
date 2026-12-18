const root = document.documentElement
const media = matchMedia('(prefers-color-scheme: dark)')
const toggle = document.querySelector('#theme')
function setTheme(mode) {
  root.dataset.theme = mode
  toggle.setAttribute('aria-label', 'Switch to ' + (mode === 'dark' ? 'light' : 'dark') + ' mode')
}
function followSystem() {
  setTheme(media.matches ? 'dark' : 'light')
}
try {
  const mode = sessionStorage.getItem('theme')
  if (mode === 'dark' || mode === 'light') setTheme(mode)
} catch {}
if (!root.dataset.theme) followSystem()
media.addEventListener('change', followSystem)
toggle.onclick = () => {
  setTheme(root.dataset.theme === 'dark' ? 'light' : 'dark')
  try { sessionStorage.setItem('theme', root.dataset.theme) } catch {}
}

const menu = document.querySelector('#menu')
function expand(open) {
  menu.setAttribute('aria-expanded', String(open))
  menu.setAttribute('aria-label', open ? 'Close menu' : 'Open menu')
}
menu.onclick = () => expand(menu.getAttribute('aria-expanded') !== 'true')
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
    expand(false)
    menu.focus()
  }
})
document.addEventListener('click', event => {
  if (!event.target.closest('header')) expand(false)
})
document.querySelector('header').addEventListener('focusout', event => {
  if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) expand(false)
})

const copy = document.querySelector('#copy')
if (copy && navigator.clipboard) {
  copy.hidden = false
  copy.onclick = async () => {
    try {
      await navigator.clipboard.writeText(document.querySelector('.terminal code').textContent)
      copy.textContent = 'Copied'
    } catch {
      copy.textContent = 'Select the commands to copy'
    }
    setTimeout(() => { copy.textContent = 'Copy commands' }, 2500)
  }
}
