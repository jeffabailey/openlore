(function () {
  'use strict';
  var menu = document.getElementById('dim');
  var box = document.getElementById('q');
  if (!menu || !box) return;

  function showExample() {
    var chosen = menu.options[menu.selectedIndex];
    if (chosen) box.placeholder = chosen.getAttribute('data-example') || '';
  }

  menu.addEventListener('change', showExample);
  // A browser that goes back to the page can restore another choice.
  window.addEventListener('pageshow', showExample);
})();
