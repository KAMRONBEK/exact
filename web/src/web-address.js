const url=/^(https?:\/\/[^/]|\/(?!\/))/i.test(raw)&&!/[\\\u0000-\u0020\u007f]/.test(raw)&&new URL(raw,location.href);
      if(!['https:','http:'].includes(url.protocol)||url.username||url.password)throw 0;
