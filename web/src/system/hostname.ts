export function validHostname(value: string) {
  return value.length <= 64 && value.split('.').every(
    (label) => /^[a-z\d](?:[a-z\d-]{0,61}[a-z\d])?$/i.test(label),
  );
}
