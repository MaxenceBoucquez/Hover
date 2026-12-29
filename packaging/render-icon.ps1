Add-Type -AssemblyName PresentationCore,WindowsBase
$ErrorActionPreference='Stop'
function Export-PlayerIcon($size,$file,$inverse=$false,$fold=$false){
 $v=[Windows.Media.DrawingVisual]::new()
 $c=$v.RenderOpen()
 $c.PushTransform([Windows.Media.ScaleTransform]::new($size/100,$size/100))
 $green=[Windows.Media.BrushConverter]::new().ConvertFromString('#1ED760')
 $black=[Windows.Media.Brushes]::Black
 $bg=$green; $fg=$black
 if($inverse){$bg=$black;$fg=$green}
 $c.DrawRoundedRectangle($bg,$null,[Windows.Rect]::new(0,0,100,100),25,25)
 if($fold){
  $c.DrawGeometry($fg,$null,[Windows.Media.Geometry]::Parse('M25 25 Q25 16 34 21 L80 46 Q87 50 80 54 L34 79 Q25 84 25 75 L25 64 L54 49 L25 49 Z'))
 }else{
  $c.DrawRoundedRectangle($fg,$null,[Windows.Rect]::new(18,36,12,28),6,6)
  $c.DrawRoundedRectangle($fg,$null,[Windows.Rect]::new(37,21,12,58),6,6)
  $c.DrawGeometry($fg,$null,[Windows.Media.Geometry]::Parse('M57 35 Q57 28 63 32 L84 46 Q90 50 84 54 L63 68 Q57 72 57 65Z'))
 }
 $c.Pop();$c.Close()
 $bmp=[Windows.Media.Imaging.RenderTargetBitmap]::new($size,$size,96,96,[Windows.Media.PixelFormats]::Pbgra32)
 $bmp.Render($v)
 $enc=[Windows.Media.Imaging.PngBitmapEncoder]::new()
 $enc.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bmp))
 $stream=[IO.File]::Create("$PWD/$file")
 try{$enc.Save($stream)}finally{$stream.Dispose()}
}
foreach($n in 32,44,50,150,310){Export-PlayerIcon $n "packaging/Assets/Icon$n.png"}
Export-PlayerIcon 128 'docs/logo.png'
