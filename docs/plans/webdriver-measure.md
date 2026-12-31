# 실제 앱 자동 실측 (개발 전용 WebDriver)

## 왜
에이전트가 화면 변경을 **실제 앱**(맥 WKWebView + 실제 Rust)에서 자동으로 잰다. 가짜 IPC를 쓴 브라우저
실측은 Rust와 WKWebView를 거치지 않는다. 맥의 WKWebView에는 CDP가 없고 `tauri-driver`는 맥을
지원하지 않아, 앱 안에 WebDriver 서버를 넣는 `tauri-plugin-wdio-webdriver`를 쓴다.

## 쓰는 법
```
node scripts/webdriver.mjs <시나리오.mjs>
```
`app`이 주는 함수는 `scripts/webdriver.mjs` 머리말에 있다. 시험 자료는 화면에서 실제 명령으로 만든다.

```js
export default async (app) => {
  await app.js(`
    const g = document.querySelector('#app').__vue_app__.config.globalProperties
    const project = g.$pinia._s.get('project')
    await project.newProject(args[0])
    project.markReady()
    await g.$router.push('/workspace')`, app.dir + '/test.db')
  await app.click('기재 유의어 점검')
  console.log(await app.js('return innerWidth'))
}
```

## 지킬 것
- 도우미를 `kill -9`로 끝내면 앱이 남는다. 남았으면 직접 끝낸다.
- 창을 손으로 닫으면 연결이 끊겨 `fetch failed`로 끝난다.
- 좁은 창에서는 왼쪽 메뉴가 접혀 글자가 없으므로, `app.click`은 `app.size`로 줄이기 전에 한다.
- `app.reload()`는 열어 둔 파일을 닫고 시작 화면으로 간다.
- **사용자의 파일을 열지 않는다.** 시험 파일은 `app.dir`에만 만든다.
- 서버에는 인증이 없다. 실행 중에는 이 PC의 어떤 프로세스든 앱을 조작할 수 있다.
- 결과를 보고할 때 검증하지 못한 것을 밝힌다: 화면 전환과 rAF 타이밍(가려진 창 때문에 끈다),
  실제 마우스·키보드 입력(스크립트로 일으킨다).

## 구조
- 앱은 `--no-watch`로 띄운다. 빌드 실패에 곧바로 끝나고, 재는 도중 다시 뜨지 않는다.
- Cargo 기능 `webdriver`. `default`가 아니고, 개발 실행이 아닌 빌드는 `compile_error!`로 막힌다.
- `TAURI_WEBDRIVER_PORT`를 줄 때만 127.0.0.1에 연다.
- 저장값 분리: 설정의 창은 `incognito`. 매뉴얼 창처럼 JS로 여는 창은 따르지 않아, 도우미가
  `CFFIXED_USER_HOME`을 임시 폴더로 준다.
- `test:rust`가 이 기능의 `cargo check`를 함께 돌려 코드가 썩지 않게 한다. 시험(`cargo test`)은 배포
  구성 그대로 기능 없이 돌린다.

## 알아 둘 것
- 켤 때마다 앱이 업데이트를 확인하느라 GitHub API를 부른다. 반복 실행은 호출 한도를 쓸 수 있다.
- Tauri를 올리는데 플러그인이 따라오지 못해 막히면, 기능과 `cargo check`를 떼고 올린다.
- `eval_with_callback`과 소켓으로 직접 통로를 만드는 대안은 버렸다. 비동기 결과, 클릭, 창 크기를
  직접 유지해야 한다.
- Windows·Linux에서는 실측해 보지 않았다.
