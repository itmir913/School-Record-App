/**
 * 첫 페인트 전에 테마를 입힌다.
 *
 * 앱 번들(main.js)은 파싱·실행에 시간이 걸려, 그전까지는 index.html에 적힌 색이 보인다.
 * 그 색을 다크로 박아 두면 라이트를 쓰는 사람은 새로 고칠 때마다 검은 화면이 번쩍인다.
 * 그래서 브라우저에 적어 둔 마지막 테마를 여기서 먼저 읽어 <html>에 표식만 남긴다.
 *
 * **키는 configStore의 THEME_STORAGE_KEY와 같아야 한다.** 한쪽만 바꾸면 조용히 어긋나
 * 시작할 때만 테마가 틀리는 증상이 된다.
 *
 * 인라인 스크립트가 아니라 파일인 이유는 CSP다 — script-src가 'self'라 인라인은 막힌다.
 */
(function () {
  try {
    var mode = localStorage.getItem('school-record-app:theme_mode')
    if (mode === 'light') document.documentElement.dataset.theme = 'light'
  } catch (e) {
    // 저장소를 못 쓰는 환경이면 기본값(다크)으로 시작한다. 앱이 뜨면 바로잡는다.
  }
})()
