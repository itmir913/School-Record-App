import { createRouter, createWebHashHistory } from 'vue-router'
import { installGuards, routes } from './routes'

const router = createRouter({
  history: createWebHashHistory(),
  routes,
})
installGuards(router)

export default router
