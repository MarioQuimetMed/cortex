import { useSyncExternalStore } from 'react';

/** Lista que se recuerda entre proyectos y que ven a la vez todos los sitios que la usan. */
function remembered(key: string, initial: string[]) {
  const read = (): string[] => {
    try { return JSON.parse(localStorage.getItem(key) ?? 'null') as string[] | null ?? initial; } catch { return initial; }
  };
  let list = read();
  const listeners = new Set<() => void>();
  const subscribe = (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; };
  return {
    use: () => useSyncExternalStore(subscribe, () => list),
    /** Lo añade al final o, si ya estaba, lo quita. */
    toggle: (item: string) => {
      list = list.includes(item) ? list.filter((x) => x !== item) : [...list, item];
      localStorage.setItem(key, JSON.stringify(list));
      listeners.forEach((l) => l());
    },
  };
}

export const favoriteFonts = remembered('fuentes', []);
/** Empieza con los colores de los estilos de Cortex. */
export const favoriteColors = remembered('colores', ['#ffffff', '#000000', '#ffe14a', '#ff9a3d', '#ff4d4d', '#c9a2ff', '#6cc4ff', '#35e06f']);
