// A moved or removed page's old path, and where it lives now. tools/gen.ts checks every entry and gives it
// to app.ts (client: the not-found page replaces the URL); tools/postbuild.ts writes dist/_redirects (301 on
// hosts that read it) and a fallback page at each old path (serve and any static host).
export const redirects: Record<string, string> = {
  '/learn/contract-for-humans/contents': '/learn/contract-for-humans',
  '/recipes/eas-android': '/recipes/expo-build-android',
  '/recipes/eas-ios': '/recipes/expo-build-ios',
  '/reference/developer/controls-control-center-the-lock-screen-the-action-button': '/reference/developer/controls-control-center-the-lock-screen-the-action-button-quick-settings',
  '/reference/developer/what-exists': '/reference/developer/runtime-font-families-and-aria-disabled',
  '/start-here': '/start',
};

export const nonPageRules: { from: string; to: string; status: number }[] = [
  { from: '/llms-full.txt', to: '/llms.txt', status: 301 },
  { from: '/developers', to: '/start', status: 301 },
  { from: '/developers/', to: '/start', status: 301 },
  { from: '/about', to: 'https://expo.dev/about', status: 301 },
  { from: '/about/', to: 'https://expo.dev/about', status: 301 },
  { from: '/contact', to: 'https://expo.dev/contact', status: 301 },
  { from: '/contact/', to: 'https://expo.dev/contact', status: 301 },
  { from: '/privacy', to: 'https://expo.dev/privacy', status: 301 },
  { from: '/privacy/', to: 'https://expo.dev/privacy', status: 301 },
];
