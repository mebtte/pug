import assert from 'node:assert/strict';
import test from 'node:test';
import { highlightScript } from '../src/tasks/highlight.ts';

test('Bash and sh highlight nested variables, comments and builtins', () => {
  const code = '# 中文注释\n\techo "你好 $name"\n';
  const result = highlightScript(code, 'bash');
  assert.equal(highlightScript(code, 'sh'), result);
  assert.match(result, /hljs-comment"># 中文注释/);
  assert.match(result, /hljs-built_in">echo/);
  assert.match(result, /hljs-string">.*hljs-variable">\$name/);
  assert.ok(result.endsWith('\n'));
});

test('switching interpreters uses the selected syntax even for partial input', () => {
  const code = 'def task(n=1):\n    print("';
  const python = highlightScript(code, 'python3');
  assert.match(python, /hljs-keyword">def/);
  assert.match(python, /hljs-number">1/);
  assert.doesNotMatch(highlightScript(code, 'bash'), /hljs-keyword">def/);
});

test('script text that resembles HTML stays inert in the highlight layer', () => {
  for (const language of ['bash', 'python3'] as const) {
    const result = highlightScript('# </span><img src=x onerror=alert(1)> &amp;', language);
    assert.doesNotMatch(result, /<img/);
    assert.match(result, /&lt;\/span&gt;&lt;img src=x onerror=alert\(1\)&gt; &amp;amp;/);
  }
});
