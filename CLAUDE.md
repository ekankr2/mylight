# MyLight

- 윈도우 x64 전용. 맥·ARM 빌드 불필요(유저 지시). 테스트·exe 빌드는 GitHub Actions `build` 워크플로에서.
- 새 칩 추가 원칙: 확인 읽기를 통과한 칩에만 쓰기, 영구 저장 명령 금지, 실기 확인 전엔 experimental.
- MSI 보드: OpenRGB 초기 버전이 칩을 망가뜨린 전력. `msi.rs` 목록 밖 보드 추가 금지, 저장 플래그(184) 항상 0. 7C56(펌웨어 조건), 112/162/761바이트 방식은 일부러 제외.
- 제외한 카드: 공용 서브시스템 ID(NVIDIA 0x10DE)는 제조사 구분 불가. AMD는 ADL 필요. EVGA·GALAX·Aura 10/20 시리즈·Palit v1 미구현.
- 커밋 이메일은 noreply(저장소 로컬 설정).
- 화면을 고치면 `shots` 워크플로가 상태별 캡처를 만든다(맥에서는 못 띄움). `gh run download -n shots`로 받아 보고, 사이트 캡처(`site/src/assets/app-*.png`)와 `docs/screenshot.png`도 바꾼다.
- 다운로드 페이지 = `site/`(Astro, bun) → `eklab.kr/software/mylight/`. 예전 주소 `/mylight/`는 `_redirects`로 넘긴다. 배포는 `cd site && bun run deploy`(자동 아님). 지원 목록은 `src/*_table.rs`를 빌드 때 읽으니 부품을 추가하면 다시 배포. exe 크기는 `site/src/text.ts`의 `SIZE`.
- 한국어 문구는 slop-check-lang `lint.py`를 통과시킨다.
