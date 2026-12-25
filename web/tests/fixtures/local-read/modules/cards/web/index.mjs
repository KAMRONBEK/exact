const reply = name => new Promise(resolve => (window.replies ??= []).push([name, resolve]));
export const signedIn = () => reply("signedIn");
export const search = ({query}) => reply(query);
