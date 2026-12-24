import hljs from 'highlight.js/lib/core';
import bash from 'highlight.js/lib/languages/bash';
import python from 'highlight.js/lib/languages/python';
import type { Script } from './types.ts';

hljs.registerLanguage('bash', bash);
hljs.registerLanguage('python', python);

// Only the highlighter's escaped markup is used for display. The original
// script stays in the textarea and is the sole source for save and run.
export function highlightScript(code: string, interpreter: Script['interpreter']) {
  const language = interpreter === 'python3' ? 'python' : 'bash';
  return hljs.highlight(code, { language, ignoreIllegals: true }).value;
}
