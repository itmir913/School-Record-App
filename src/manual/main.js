// 사용 설명서 창(#57). 앱과 같은 색 토큰(style.css)을 쓰고, 설명서 전용 배치는 manual.css에 둔다.
import {createApp} from 'vue'
import '../style.css'
import './manual.css'
import ManualApp from './ManualApp.vue'

createApp(ManualApp).mount('#manual')
