export type Period = 'pagi' | 'siang' | 'sore' | 'malam'

export interface Scene {
  id: string
  place: string
  region: string
  period: Period
  photographer: string
  source: string
  /** Titik fokus untuk background-position saat jendela sempit. */
  focus: string
}

const u = (id: string): string => `https://unsplash.com/photos/${id}`

/** Semua foto memakai Lisensi Unsplash dan disertakan di dalam aplikasi. */
export const SCENES: Scene[] = [
  { id: 'bromo-pagi', place: 'Bromo', region: 'Jawa Timur', period: 'pagi', photographer: 'Thomas Ciszewski', source: u('VcpMPsf_Ex0'), focus: '60% 40%' },
  { id: 'rinjani', place: 'Rinjani', region: 'Nusa Tenggara Barat', period: 'pagi', photographer: 'Joshua Kettle', source: u('igX4iPNC4_A'), focus: '55% 35%' },
  { id: 'bromo-kabut', place: 'Bromo', region: 'Jawa Timur', period: 'pagi', photographer: 'Zhifei Zhou', source: u('q3xxqZT403o'), focus: '65% 50%' },
  { id: 'raja-ampat', place: 'Raja Ampat', region: 'Papua Barat Daya', period: 'siang', photographer: 'Erick Morales Oyola', source: u('odfWue8fwuE'), focus: '50% 60%' },
  { id: 'komodo', place: 'Pulau Padar', region: 'Nusa Tenggara Timur', period: 'siang', photographer: 'dwi damarnesia', source: u('GlxYs8WlgkU'), focus: '50% 40%' },
  { id: 'ijen', place: 'Kawah Ijen', region: 'Jawa Timur', period: 'siang', photographer: 'Asap PANG', source: u('OizgJ82f5-4'), focus: '40% 55%' },
  { id: 'sawah', place: 'Jatiluwih', region: 'Bali', period: 'siang', photographer: 'Eyestetix Studio', source: u('EjetrYcgMhk'), focus: '50% 50%' },
  { id: 'padar', place: 'Labuan Bajo', region: 'Nusa Tenggara Timur', period: 'sore', photographer: 'william kusno', source: u('tq_h8bCNhKQ'), focus: '50% 40%' },
  { id: 'bromo-awan', place: 'Bromo', region: 'Jawa Timur', period: 'sore', photographer: 'Arya Krisdyantara', source: u('verlQNDfi0Y'), focus: '45% 40%' },
  { id: 'sumba', place: 'Sumba', region: 'Nusa Tenggara Timur', period: 'malam', photographer: 'Riyanthi Sianturi', source: u('9VNzXjUsvBI'), focus: '50% 70%' },
  { id: 'bromo-malam', place: 'Bromo', region: 'Jawa Timur', period: 'malam', photographer: 'Fadhila Nurhakim', source: u('O_zUEGi7lnY'), focus: '50% 70%' }
]

export function periodAt(hour: number): Period {
  if (hour >= 4 && hour < 10) return 'pagi'
  if (hour >= 10 && hour < 15) return 'siang'
  if (hour >= 15 && hour < 19) return 'sore'
  return 'malam'
}

/** Latar mengikuti jam dan berganti tiap hari, kecuali pengguna memilih satu foto. */
export function sceneFor(date: Date, chosen: string): Scene {
  const fixed = SCENES.find((s) => s.id === chosen)
  if (fixed) return fixed
  const period = periodAt(date.getHours())
  const pool = SCENES.filter((s) => s.period === period)
  const day = Math.floor((date.getTime() - date.getTimezoneOffset() * 60_000) / 86_400_000)
  // Lewat tengah malam masih malam yang sama; jangan ganti foto pada pukul 00.00.
  const night = period === 'malam' && date.getHours() < 4 ? day - 1 : day
  return pool[night % pool.length]!
}
