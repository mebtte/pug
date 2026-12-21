import styles from './shared.module.css';
import { localPath } from './path';

export function Brand({ compact = false }: { compact?: boolean }) {
  return (
    <div className={styles.brand}>
      <img src={localPath('pug.svg')} alt={compact ? 'Pug' : ''} width="44" height="40" />
      {!compact && 'Pug'}
    </div>
  );
}
