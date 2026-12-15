# 기여 규칙

## 커밋 규칙

- 커밋 작성자(author, committer)는 작업하는 사람의 로컬 git 설정(`user.name`, `user.email`)을 그대로 씁니다.
  AI 도구의 이름이나 `noreply@anthropic.com` 같은 주소를 쓰지 않습니다.
- 커밋 메시지와 PR 본문에 AI 도구 표기를 넣지 않습니다.
  예: `Co-Authored-By: Claude ...` 줄, "Generated with Claude Code" 문구.
  이런 줄이 있으면 GitHub의 contributor 목록에 따로 표시됩니다.
- 커밋 메시지는 첫 줄에 바뀐 내용을 영어 명령형으로 짧게 쓰고, 한 줄 띄운 뒤 이유를 적습니다.
- push 하기 전에 다음 명령이 아무것도 출력하지 않는지 확인합니다.
  ```bash
  git log --format='%an %ae %cn %ce%n%B' upstream/main..HEAD | grep -i -E 'claude|anthropic'
  ```
