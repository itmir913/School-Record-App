import { createApp } from 'vue'
import { createPinia } from 'pinia'
import './style.css'
import router from './router'
import App from './App.vue'
import { installReloadBlock } from './composables/blockReload'

installReloadBlock(window, { blockContextMenu: import.meta.env.PROD })

createApp(App).use(createPinia()).use(router).mount('#app')
