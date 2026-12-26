/** Sambungan ke Rust. Situs web tidak punya izin untuk memakainya; lihat src-tauri/capabilities. */
interface Tauri { invoke: (cmd: string, args: unknown) => Promise<unknown> }

export const caller = (command: 'shell' | 'page') => <T = unknown>(name: string, arg: unknown = null): Promise<T> =>
  (window as unknown as { __TAURI_INTERNALS__: Tauri }).__TAURI_INTERNALS__.invoke(command, { name, arg }) as Promise<T>

/** Perintah untuk shell komputer; hanya halaman terminal yang diizinkan. */
export const shellCall = <T = unknown>(name: string, id: number, data: unknown = null): Promise<T> =>
  (window as unknown as { __TAURI_INTERNALS__: Tauri }).__TAURI_INTERNALS__.invoke('terminal', { name, id, data }) as Promise<T>

export function listen(run: (event: string, data: unknown) => void): void {
  Object.assign(window, { lavoraPeristiwa: run })
}

/** Tema dari Pengaturan menang atas tema sistem. Nilai awalnya sudah dipasang Rust di elemen html. */
export function applyTheme(theme: string, secret: boolean): void {
  document.documentElement.dataset['tema'] = secret ? 'dark' : theme
}
