# MyLight

- 윈도우 x64 전용. 맥·ARM 빌드 불필요(유저 지시). 테스트·exe 빌드는 GitHub Actions `build` 워크플로에서.
- 새 칩 추가 원칙: 확인 읽기를 통과한 칩에만 쓰기, 영구 저장 명령 금지, 실기 확인 전엔 experimental.
- MSI 보드: OpenRGB 초기 버전이 칩을 망가뜨린 전력. `msi.rs` 목록 밖 보드 추가 금지, 저장 플래그(184) 항상 0. 7C56(펌웨어 조건), 112/162/761바이트 방식은 일부러 제외.
- 제외한 카드: 공용 서브시스템 ID(NVIDIA 0x10DE)는 제조사 구분 불가. AMD는 ADL 필요. EVGA·GALAX·Aura 10/20 시리즈·Palit v1 미구현.
- 커밋 이메일은 noreply(저장소 로컬 설정).
