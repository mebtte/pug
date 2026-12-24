import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import { highlightScript } from './highlight';
import type { Script } from './types';
import styles from './code.module.css';

export function Code({ value, interpreter, change }: {
  value: string;
  interpreter: Script['interpreter'];
  change: (value: string) => void;
}) {
  const gutter = useRef<HTMLPreElement>(null);
  const paint = useRef<HTMLPreElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const [composing, setComposing] = useState(false);
  // Let the browser draw IME candidates and oversized pastes as plain text.
  const plain = composing || value.length > 65536;
  const html = useMemo(() => plain ? '' : highlightScript(value, interpreter), [value, interpreter, plain]);
  const count = value.split('\n').length;
  const lines = useMemo(() => Array.from({ length: count }, (_, i) => i + 1).join('\n'), [count]);

  // Translate both layers by the textarea's actual offset. The horizontal
  // scrollbar can make its last visible row shorter than the gutter.
  function align() {
    if (!area.current || !paint.current || !gutter.current) return;
    const { scrollTop, scrollLeft } = area.current;
    gutter.current.style.transform = `translateY(${-scrollTop}px)`;
    paint.current.style.transform = `translate(${-scrollLeft}px, ${-scrollTop}px)`;
  }
  useLayoutEffect(align, [value, html]);

  return (
    <div className={styles.code} data-plain={plain}>
      <pre className={styles.gutter} aria-hidden="true" ref={gutter}>{lines}</pre>
      <div className={styles.field}>
        <pre className={styles.paint} aria-hidden="true" ref={paint} dangerouslySetInnerHTML={{ __html: html }} />
        <textarea id="task-code" value={value} ref={area} wrap="off" spellCheck={false} autoComplete="off"
          placeholder="在这里编写脚本" autoCapitalize="off" autoCorrect="off" onScroll={align}
          onCompositionStart={() => setComposing(true)} onCompositionEnd={() => setComposing(false)}
          onChange={event => change(event.currentTarget.value)} />
      </div>
    </div>
  );
}
