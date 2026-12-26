import type { Theme } from 'vitepress'
import DefaultTheme from 'vitepress/theme'
import { h } from 'vue'
import ByStrictNull from './components/ByStrictNull.vue'
import ReleaseList from './components/ReleaseList.vue'
import ReleaseMeta from './components/ReleaseMeta.vue'
import Screenshot from './components/Screenshot.vue'
import './custom.css'

export default {
  extends: DefaultTheme,
  Layout: () => h(DefaultTheme.Layout, null, { 'home-hero-info-before': () => h(ByStrictNull) }),
  enhanceApp({ app }) {
    app.component('Screenshot', Screenshot)
    app.component('ReleaseList', ReleaseList)
    app.component('ReleaseMeta', ReleaseMeta)
  },
} satisfies Theme
