// 원격 제어 중 메뉴 막대 표시 (Miles Desktop 호스트가 osascript -l JavaScript 로 실행).
// 인자: 표시 글, 도움말, host-live 파일 경로. host-live 가 3초 넘게 갱신되지 않으면 스스로 끝난다 (호스트는 1초마다 갱신, 강제 종료 뒤 4초 안에 사라짐)
// (호스트가 비정상 종료해도 표시가 남지 않도록).
ObjC.import('Cocoa');
function run(argv) {
  const label = argv[0], tip = argv[1], live = argv[2];
  const app = $.NSApplication.sharedApplication;
  app.setActivationPolicy($.NSApplicationActivationPolicyAccessory);
  const item = $.NSStatusBar.systemStatusBar.statusItemWithLength($.NSVariableStatusItemLength);
  item.button.title = label;
  item.button.toolTip = tip;
  const fm = $.NSFileManager.defaultManager;
  ObjC.registerSubclass({
    name: 'MilesLiveWatch',
    methods: {
      'tick:': {
        types: ['void', ['id']],
        implementation: function (t) {
          const a = fm.attributesOfItemAtPathError(live, null);
          const stale = !a || a.isNil() || $.NSDate.date.timeIntervalSinceDate(a.fileModificationDate) > 3;
          if (stale) app.terminate(null);
        },
      },
    },
  });
  const w = $.MilesLiveWatch.alloc.init;
  $.NSTimer.scheduledTimerWithTimeIntervalTargetSelectorUserInfoRepeats(1, w, 'tick:', null, true);
  app.run;
}
