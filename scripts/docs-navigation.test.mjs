import assert from 'node:assert/strict'
import { globSync, readFileSync } from 'node:fs'
import { extname, join, relative, sep } from 'node:path'
import test from 'node:test'

const dist = 'docs/.vitepress/dist'
const site = new URL('https://wisdoverse.github.io/Wisdoverse-Nexus/')

test('rendered navigation links resolve within the documentation site', () => {
  const files = new Set(globSync('**/*', { cwd: dist, withFileTypes: true })
    .filter(entry => entry.isFile())
    .map(entry => relative(dist, join(entry.parentPath, entry.name)).replaceAll(sep, '/')))
  const pages = [...files].filter(file => file.endsWith('.html'))
  assert.ok(pages.length, 'Build the documentation first.')

  const missing = new Map()
  let checked = 0
  for (const page of pages) {
    const base = new URL(page, site)
    const html = readFileSync(join(dist, page), 'utf8')
    for (const [, , href] of html.matchAll(/<a\b[^>]*?\shref=(["'])(.*?)\1/gi)) {
      if (!href || href.startsWith('#')) continue
      const url = new URL(href, base)
      if (url.origin !== site.origin) continue

      checked++
      const path = decodeURIComponent(url.pathname.slice(site.pathname.length))
      const file = url.pathname.endsWith('/') ? path + 'index.html' : path
      const found = files.has(file) || (!extname(file) && files.has(file + '.html'))
      if (!url.pathname.startsWith(site.pathname) || !found) missing.set(url.pathname, page)
    }
  }

  assert.ok(checked, 'No local navigation links found.')
  const errors = Array.from(missing, ([target, page]) => `${page} → ${target}`)
  assert.equal(missing.size, 0, errors.join('\n'))
})
