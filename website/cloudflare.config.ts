import { defineConfig } from 'cf/config'

// The site is plain files: `npm run deploy` builds them with VitePress and
// uploads .vitepress/dist as a Worker that only serves static assets.
export default defineConfig({
  worker: {
    name: 'portreeve',
    compatibilityDate: '2026-12-12',
    // portreeve.app is the site. portreeve.sh hands out the install scripts,
    // which are files of the site: rules on that zone turn / into /install.sh
    // and /ps into /install.ps1, and send every other address to portreeve.app.
    // portreeve.run is sent to portreeve.app whole, by a rule on its zone.
    domains: ['portreeve.app', 'portreeve.sh', 'portreeve.run'],
    // The address the site had before its domains keeps working, and so do
    // the preview addresses of other branches.
    workersDev: true,
    previewUrls: true,
    assets: {
      // An address that matches no page gets VitePress's 404.html.
      notFoundHandling: '404-page',
    },
  },
})
