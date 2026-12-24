// Safari runs this in a page that the reader shares, and gives the result to Page.swift.
var ExtensionPreprocessingJS = {
  run: function (extension) {
    var link = document.querySelector('link[rel~=canonical]');
    extension.completionFunction({
      title: document.title,
      url: location.href,
      canonical: link ? link.href : '',
    });
  },
};
