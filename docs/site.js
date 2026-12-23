// Botón de idioma de la página. Las capturas cambian con él: img/<idioma>/<nombre>.png.
(function () {
  var root = document.documentElement;
  // El script de la cabecera ya eligió el idioma antes de pintar.
  var lang = root.getAttribute("data-lang") === "es" ? "es" : "en";

  function apply(l) {
    root.setAttribute("data-lang", l);
    root.setAttribute("lang", l);
    document.title = l === "es"
      ? "Horizon dsOverlay: más Discord, sin tocar Discord"
      : "Horizon dsOverlay: more Discord, without touching Discord";
    var shots = document.querySelectorAll("img[data-shot]");
    for (var i = 0; i < shots.length; i++) {
      shots[i].src = "img/" + l + "/" + shots[i].getAttribute("data-shot") + ".png";
    }
  }

  apply(lang);
  var button = document.getElementById("lang");
  if (button) {
    button.addEventListener("click", function () {
      lang = lang === "es" ? "en" : "es";
      try { localStorage.setItem("hz-lang", lang); } catch (e) {}
      apply(lang);
    });
  }
})();
