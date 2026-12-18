// Shows the number of the latest published release from /api/latest.
// Without an answer the page keeps "The latest version for Mac and Windows".
const slots = document.querySelectorAll('[data-latest]')
if (slots.length) {
  fetch('/api/latest', { headers: { accept: 'application/json' } })
    .then(response => response.ok ? response.json() : null)
    .then(release => {
      const version = release?.version
      if (typeof version !== 'string' || !/^\d+\.\d+\.\d+$/.test(version)) return
      for (const slot of slots) {
        slot.querySelector('[data-version]').textContent = version
        slot.classList.add('known')
      }
    })
    .catch(() => {})
}
